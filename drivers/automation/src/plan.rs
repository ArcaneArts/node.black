//! What an automation does: what starts it, and its steps.
//!
//! People and programs write it as one piece of JSON, with steps in steps. It is
//! kept as records, so that history says which step changed. Both are read here,
//! and only here: whatever is refused when it is saved can never run.

use crate::times::{Clock, Every, Schedule};
use crate::value::{self, Scope};
use nbk_driver::*;
use std::collections::BTreeSet;

/// The most steps there can be.
const STEPS: usize = 100;
/// How deep steps can be in steps.
const DEEP: usize = 3;

/// What can happen to a node or a record, by the names of [`Done`].
pub(crate) const HAPPENS: &[&str] = &[
    "made", "wrote", "moved", "shared", "trashed", "restored", "added", "changed", "removed",
];
/// What a step can do.
pub(crate) const DOES: &[&str] = &[
    "call", "create", "write", "move", "trash", "restore", "link", "comment", "find", "tell",
    "wait", "only_if", "for_each",
];
/// How two values can be compared.
pub(crate) const IS: &[&str] = &[
    "is", "is_not", "has", "has_not", "one_of", "starts", "ends", "above", "below", "at_least",
    "at_most", "empty", "filled",
];

#[derive(Debug, Clone)]
pub(crate) struct Plan {
    pub start: Start,
    pub steps: Vec<Step>,
}

#[derive(Debug, Clone)]
pub(crate) struct Start {
    pub when: When,
    pub only: Vec<Cond>,
    pub zone: String,
}

#[derive(Debug, Clone)]
pub(crate) enum When {
    /// Only when somebody says so.
    Hand,
    Happens(Happens),
    Time(Schedule),
}

/// Something that happens somewhere.
#[derive(Debug, Clone)]
pub(crate) struct Happens {
    /// The place, as a ref.
    pub at: String,
    pub what: String,
    /// Only to this kind of node.
    pub kind: String,
    /// Only to this type of record.
    pub record: String,
    /// Only if this field changes, and only to this.
    pub field: String,
    pub to: Value,
}

#[derive(Debug, Clone)]
pub(crate) struct Step {
    pub id: String,
    /// What people call it.
    pub title: String,
    pub does: Does,
}

#[derive(Debug, Clone)]
pub(crate) enum Does {
    /// An operation in another node, with its input. Values are not in it yet.
    Do(String, Value),
    /// Records somewhere, for the steps after it.
    Find {
        at: String,
        record: String,
        only: Vec<Cond>,
        most: usize,
    },
    Tell {
        who: Value,
        text: String,
    },
    /// So many milliseconds.
    Wait(Time),
    /// Until a moment, which is a value.
    // Waiting for the end of a job on a computer goes here. The README says how.
    Until(String),
    /// Goes on only if these hold.
    OnlyIf(Vec<Cond>),
    /// The same steps for each of several things.
    Each(Value, Vec<Step>),
}

/// Something that holds or not.
#[derive(Debug, Clone)]
pub(crate) enum Cond {
    One {
        what: Value,
        is: String,
        value: Value,
    },
    All(Vec<Cond>),
    Any(Vec<Cond>),
    None(Vec<Cond>),
}

fn wrong(field: &str, why: impl Into<String>) -> Error {
    Error::bad_input(field, why)
}

fn text(fields: &Fields, name: &str) -> Result<String> {
    match fields.get(name) {
        None | Some(Value::Null) => Ok(String::new()),
        Some(Value::String(text)) => Ok(text.clone()),
        Some(_) => Err(wrong(name, "is a text")),
    }
}

fn needed(fields: &Fields, name: &str) -> Result<String> {
    let text = text(fields, name)?;
    match text.trim().is_empty() {
        true => Err(wrong(name, "is needed")),
        false => Ok(text),
    }
}

fn there(fields: &Fields, name: &str) -> Value {
    fields.get(name).cloned().unwrap_or_default()
}

/// The node a ref leads to or into, as a ref.
pub(crate) fn node_of(at: &str) -> &str {
    let end = at.find(['#', '/']).unwrap_or(at.len());
    &at[..end]
}

impl Cond {
    fn read(value: &Value, names: &[&str]) -> Result<Self> {
        let bad = |why: &str| wrong("only", why);
        let all = value
            .as_object()
            .ok_or_else(|| bad("a condition has a what, an is and a value"))?;
        for (name, make) in [
            ("all", Self::All as fn(Vec<Self>) -> Self),
            ("any", Self::Any),
            ("none", Self::None),
        ] {
            if let Some(inner) = all.get(name) {
                return Ok(make(Self::read_all(inner, names)?));
            }
        }
        let is = all
            .get("is")
            .and_then(Value::as_str)
            .unwrap_or("is")
            .to_owned();
        if !IS.contains(&is.as_str()) {
            return Err(bad(&format!(
                "{is:?} is no way to compare. There are {}",
                IS.join(", ")
            )));
        }
        let (what, than) = (there(all, "what"), there(all, "value"));
        if what.is_null() {
            return Err(bad("a condition needs a what, such as {start.subject}"));
        }
        value::check(&what, names)?;
        value::check(&than, names)?;
        Ok(Self::One {
            what,
            is,
            value: than,
        })
    }

    fn read_all(value: &Value, names: &[&str]) -> Result<Vec<Self>> {
        match value {
            Value::Null => Ok(vec![]),
            Value::Array(all) => all.iter().map(|one| Self::read(one, names)).collect(),
            one => Ok(vec![Self::read(one, names)?]),
        }
    }

    pub fn holds(&self, scope: &Scope) -> Result<bool> {
        Ok(match self {
            Self::All(all) => holds(all, scope)?,
            Self::Any(any) => {
                let mut found = false;
                for one in any {
                    found |= one.holds(scope)?;
                }
                found
            }
            Self::None(none) => {
                let mut found = false;
                for one in none {
                    found |= one.holds(scope)?;
                }
                !found
            }
            Self::One { what, is, value } => compare(&scope.fill(what)?, is, &scope.fill(value)?),
        })
    }

    /// Whether this looks at something, such as what came with a mail.
    fn mentions(&self, of: &str, field: &str) -> bool {
        match self {
            Self::All(all) | Self::Any(all) | Self::None(all) => {
                all.iter().any(|one| one.mentions(of, field))
            }
            Self::One { what, value, .. } => {
                value::mentions(what, of, field) || value::mentions(value, of, field)
            }
        }
    }
}

/// Whether all of them hold.
pub(crate) fn holds(all: &[Cond], scope: &Scope) -> Result<bool> {
    for one in all {
        if !one.holds(scope)? {
            return Ok(false);
        }
    }
    Ok(true)
}

fn is_empty(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::String(text) => text.trim().is_empty(),
        Value::Array(all) => all.is_empty(),
        _ => false,
    }
}

/// Compares the way people mean it: letter case does not matter, and what is not
/// there is not more or less than anything.
fn compare(what: &Value, is: &str, than: &Value) -> bool {
    let small = |value: &Value| value::plain(value).trim().to_lowercase();
    let same = |a: &Value, b: &Value| match (a, b) {
        (Value::Number(a), Value::Number(b)) => a.as_f64() == b.as_f64(),
        // Nothing and "no" are the same for a box that nobody ticked.
        (Value::Null, Value::Bool(no)) | (Value::Bool(no), Value::Null) => !no,
        _ => small(a) == small(b),
    };
    let has = || match what {
        Value::Array(all) => all
            .iter()
            .any(|one| same(one, than) || small(one).contains(&small(than))),
        _ => small(what).contains(&small(than)),
    };
    let order = || {
        let number = |value: &Value| match value {
            Value::String(text) => text.trim().parse().ok(),
            other => other.as_f64(),
        };
        match (number(what), number(than)) {
            _ if is_empty(what) || is_empty(than) => None,
            (Some(a), Some(b)) => a.partial_cmp(&b),
            // Days are written so that they sort as text.
            _ => Some(small(what).cmp(&small(than))),
        }
    };
    match is {
        "is" => same(what, than),
        "is_not" => !same(what, than),
        "has" => !is_empty(than) && has(),
        "has_not" => is_empty(than) || !has(),
        "one_of" => match than {
            Value::Array(all) => all.iter().any(|one| same(what, one)),
            one => same(what, one),
        },
        "starts" => small(what).starts_with(&small(than)),
        "ends" => small(what).ends_with(&small(than)),
        "above" => order().is_some_and(std::cmp::Ordering::is_gt),
        "below" => order().is_some_and(std::cmp::Ordering::is_lt),
        "at_least" => order().is_some_and(std::cmp::Ordering::is_ge),
        "at_most" => order().is_some_and(std::cmp::Ordering::is_le),
        "empty" => is_empty(what),
        _ => !is_empty(what),
    }
}

impl Start {
    fn read(fields: &Fields) -> Result<Self> {
        let names = ["start", "run"];
        let zone = text(fields, "zone")?;
        // Only to find out whether there is such a zone.
        Clock::new(&zone)?;
        let when = match text(fields, "when")?.as_str() {
            "" | "hand" => When::Hand,
            "happens" => {
                let what = needed(fields, "what")?;
                if !HAPPENS.contains(&what.as_str()) {
                    let why = format!(
                        "{what:?} is nothing that happens. There are {}",
                        HAPPENS.join(", ")
                    );
                    return Err(wrong("what", why));
                }
                let at = needed(fields, "at")?;
                if !at.starts_with("node:") {
                    return Err(wrong("at", "is the ref of a node"));
                }
                When::Happens(Happens {
                    at,
                    what,
                    kind: text(fields, "kind")?,
                    record: text(fields, "record")?,
                    field: text(fields, "field")?,
                    to: there(fields, "to"),
                })
            }
            "time" => {
                let first = fields.get("first").and_then(Value::as_i64);
                let first = first.ok_or_else(|| wrong("first", "is the first time it starts"))?;
                let every = Every::read(&there(fields, "every"))?;
                When::Time(Schedule { first, every })
            }
            other => {
                let why = format!("{other:?} starts nothing. There are hand, happens and time");
                return Err(wrong("when", why));
            }
        };
        Ok(Self {
            when,
            only: Cond::read_all(&there(fields, "only"), &names)?,
            zone,
        })
    }
}

/// The input of the operation that a step does.
fn operation(does: &str, fields: &Fields) -> Result<Value> {
    let name = |fields: &Fields| needed(fields, "name");
    // Either words or a file, and nothing if there is neither.
    let contents = |mut out: Value| {
        let (text, file) = (there(fields, "text"), there(fields, "file"));
        match (text.is_null(), file.is_null()) {
            (false, true) => out["text"] = text,
            (true, false) => out["blob"] = json!({ "file": file }),
            (true, true) => {}
            _ => return Err(wrong("file", "has a text or a file, and not both")),
        }
        Ok(out)
    };
    let at = needed(fields, "at")?;
    Ok(match does {
        "call" => json!({
            "ref": at,
            "action": match needed(fields, "action")? {
                // Whoever sends something must not choose what is done with it.
                action if value::is_open(&action) => {
                    return Err(wrong("action", "is one action, and no value"));
                }
                action => action,
            },
            "on": there(fields, "on"),
            "input": match there(fields, "input") {
                Value::Null => json!({}),
                input if input.is_object() => input,
                _ => return Err(wrong("input", "has a value for each name")),
            },
        }),
        "create" => {
            let mut new = json!({ "in": at, "name": name(fields)?, "rename": true });
            for (from, to) in [("kind", "kind"), ("input", "input")] {
                if let Some(value) = fields.get(from).filter(|value| !value.is_null()) {
                    new[to] = value.clone();
                }
            }
            contents(new)?
        }
        "write" => contents(json!({ "ref": at }))?,
        "move" => json!({
            "ref": at,
            "to": there(fields, "to"),
            "name": there(fields, "name"),
            "rename": true,
        }),
        "link" => json!({
            "to": at,
            "in": needed(fields, "to")?,
            "name": there(fields, "name"),
            "rename": true,
        }),
        "comment" => json!({ "ref": at, "text": needed(fields, "text")? }),
        _ => json!({ "ref": at }),
    })
}

/// How long a step waits.
fn wait(fields: &Fields) -> Result<Does> {
    if let Some(until) = fields.get("until").filter(|until| !until.is_null()) {
        let text = until
            .as_str()
            .ok_or_else(|| wrong("until", "is a value, such as {start.due}"))?;
        return Ok(Does::Until(text.to_owned()));
    }
    let n = fields.get("n").and_then(Value::as_i64);
    let n = n
        .filter(|n| (1..=10_000).contains(n))
        .ok_or_else(|| wrong("n", "is how long to wait"))?;
    let unit = match text(fields, "unit")?.as_str() {
        "minutes" => 60_000,
        "hours" => 3_600_000,
        "days" => 86_400_000,
        "weeks" => 7 * 86_400_000,
        _ => return Err(wrong("unit", "is minutes, hours, days or weeks")),
    };
    Ok(Does::Wait(n * unit))
}

impl Step {
    /// Reads a step, and those that are in it. `names` is what is known before it.
    fn read(record: &Record, all: &[Record], names: &[&str], deep: usize) -> Result<Self> {
        let fields = &record.fields;
        let title = all
            .iter()
            .find(|it| it.kind == "title" && it.id == record.id);
        let does = needed(fields, "does")?;
        if !DOES.contains(&does.as_str()) {
            let why = format!(
                "{does:?} is nothing a step does. There are {}",
                DOES.join(", ")
            );
            return Err(wrong("does", why));
        }
        let does = match does.as_str() {
            "only_if" => match Cond::read_all(&there(fields, "only"), names)? {
                only if only.is_empty() => return Err(wrong("only", "is needed")),
                only => Does::OnlyIf(only),
            },
            "for_each" => {
                if deep >= DEEP {
                    return Err(wrong("steps", "cannot be deeper in each other"));
                }
                let over = there(fields, "over");
                if over.is_null() {
                    return Err(wrong("over", "is several things, such as {start.attached}"));
                }
                value::check(&over, names)?;
                let mut names = names.to_vec();
                names.push("each");
                Does::Each(over, Self::read_in(&record.id, all, &names, deep + 1)?)
            }
            "wait" => wait(fields)?,
            "tell" => Does::Tell {
                who: match there(fields, "who") {
                    Value::Null => return Err(wrong("who", "is needed")),
                    who => who,
                },
                text: needed(fields, "text")?,
            },
            "find" => Does::Find {
                at: needed(fields, "at")?,
                record: needed(fields, "record")?,
                // About each of the records there.
                only: {
                    let names = [names, &["each"]].concat();
                    Cond::read_all(&there(fields, "only"), &names)?
                },
                most: match fields.get("n").and_then(Value::as_u64) {
                    None => 100,
                    Some(n) => usize::try_from(n).unwrap_or(100).clamp(1, 100),
                },
            },
            op => Does::Do(op.to_owned(), operation(op, fields)?),
        };
        // Everything that can have a value in it, wherever it ends up.
        for name in [
            "at", "to", "on", "name", "kind", "input", "text", "file", "who", "until",
        ] {
            value::check(&there(fields, name), names).map_err(|e| match e {
                Error::BadInput { why, .. } => wrong(name, why),
                e => e,
            })?;
        }
        Ok(Self {
            id: record.id.clone(),
            title: title.map_or_else(String::new, |title| title.text("text").to_owned()),
            does,
        })
    }

    fn read_in(inside: &str, all: &[Record], names: &[&str], deep: usize) -> Result<Vec<Self>> {
        let mut names = names.to_vec();
        let mut out = Vec::new();
        let steps = all.iter().filter(|record| record.kind == "step");
        for record in steps.filter(|record| record.text("inside") == inside) {
            let step = Self::read(record, all, &names, deep).map_err(|e| match e {
                Error::BadInput { field, why } => wrong(&format!("{}.{field}", record.id), why),
                e => e,
            })?;
            out.push(step);
            names.push(&record.id);
        }
        Ok(out)
    }

    /// Every step in a list, with those in them.
    fn each<'a>(all: &'a [Self], out: &mut Vec<&'a Self>) {
        for step in all {
            out.push(step);
            if let Does::Each(_, inner) = &step.does {
                Self::each(inner, out);
            }
        }
    }
}

impl Plan {
    /// Reads what is kept. `None` if nobody has said yet what it does.
    pub fn read(mut records: Vec<Record>) -> Result<Option<Self>> {
        records.sort_by_key(|record| record.number("pos").unwrap_or_default());
        let Some(at) = records.iter().position(|record| record.kind == "start") else {
            return Ok(None);
        };
        let start = Start::read(&records.remove(at).fields)?;
        let steps = || records.iter().filter(|record| record.kind == "step");
        if steps().count() > STEPS {
            return Err(wrong("steps", format!("are more than {STEPS}")));
        }
        for record in steps() {
            let inside = record.text("inside");
            let holds = |other: &Record| other.id == inside && other.text("does") == "for_each";
            if !inside.is_empty() && !steps().any(holds) {
                return Err(wrong(
                    &format!("{}.inside", record.id),
                    "is no step for each of several things",
                ));
            }
        }
        let steps = Step::read_in("", &records, &["start", "run"], 1)?;
        Ok(Some(Self { start, steps }))
    }

    /// Every step, also those in others.
    pub fn all(&self) -> Vec<&Step> {
        let mut out = Vec::new();
        Step::each(&self.steps, &mut out);
        out
    }

    /// The nodes it uses, and whether it has to change something there. Those that
    /// only become known when it runs are not in here. They have to be in one of
    /// these.
    pub fn places(&self) -> Vec<(String, bool)> {
        let mut out: Vec<(String, bool)> = Vec::new();
        let mut add = |at: &str, writes: bool| {
            if !at.starts_with("node:") || value::is_open(at) {
                return;
            }
            let at = node_of(at);
            match out.iter_mut().find(|(known, _)| known == at) {
                Some((_, known)) => *known |= writes,
                None => out.push((at.to_owned(), writes)),
            }
        };
        if let When::Happens(it) = &self.start.when {
            add(&it.at, false);
        }
        for step in self.all() {
            match &step.does {
                Does::Do(op, input) => {
                    let text = |name: &str| input[name].as_str().unwrap_or_default().to_owned();
                    let target = match op.as_str() {
                        "create" | "link" => text("in"),
                        _ => text("ref"),
                    };
                    add(&target, true);
                    match op.as_str() {
                        "move" => add(&text("to"), true),
                        "link" => add(&text("to"), false),
                        _ => {}
                    }
                    files_in(input, &mut |at| add(at, false));
                }
                Does::Find { at, .. } => add(at, false),
                _ => {}
            }
        }
        out
    }

    /// Whether anything asks for the files that came with what started it.
    pub fn wants_attached(&self) -> bool {
        let asks = |value: &Value| value::mentions(value, "start", "attached");
        self.start
            .only
            .iter()
            .any(|one| one.mentions("start", "attached"))
            || self.all().iter().any(|step| match &step.does {
                Does::Do(_, input) => asks(input),
                Does::Each(over, _) => asks(over),
                Does::OnlyIf(only) | Does::Find { only, .. } => {
                    only.iter().any(|one| one.mentions("start", "attached"))
                }
                Does::Tell { who, text } => asks(who) || asks(&json!(text)),
                Does::Until(until) => asks(&json!(until)),
                Does::Wait(_) => false,
            })
    }
}

/// Every file that is named somewhere in an input.
fn files_in(value: &Value, each: &mut impl FnMut(&str)) {
    match value {
        Value::Object(all) => {
            if let (1, Some(Value::String(at))) = (all.len(), all.get("file")) {
                each(at);
            }
            all.values().for_each(|one| files_in(one, each));
        }
        Value::Array(all) => all.iter().for_each(|one| files_in(one, each)),
        _ => {}
    }
}

/// Turns what somebody wrote into records, with steps in steps laid out flat. IDs
/// that are missing are made up, and stay.
pub(crate) fn records(start: &Value, steps: &Value) -> Result<Vec<Record>> {
    let fields = |value: &Value, field: &str| match value {
        Value::Null => Ok(Fields::new()),
        Value::Object(all) => Ok(all.clone()),
        _ => Err(wrong(field, "has a value for each name")),
    };
    let mut first = Record::new("start", "start");
    first.fields = fields(start, "start")?;
    // Worked out here, or when somebody looks.
    for name in ["places", "on", "behind"] {
        first.fields.remove(name);
    }
    let mut out = vec![first];
    let mut taken = BTreeSet::from(["start", "run", "each"].map(str::to_owned));
    given(steps, &mut taken)?;
    lay_out(steps, "", 1, &mut taken, &mut out)?;
    for record in &mut out {
        record.fields.retain(|_, value| !value.is_null());
    }
    Ok(out)
}

/// The IDs that whoever wrote it chose.
fn given(steps: &Value, taken: &mut BTreeSet<String>) -> Result<()> {
    for step in steps.as_array().into_iter().flatten() {
        if let Some(id) = step["id"].as_str() {
            let fine = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_';
            if id.is_empty() || id.len() > 40 || !id.chars().all(fine) {
                return Err(wrong(
                    "id",
                    format!("{id:?} has to be small letters, digits and _"),
                ));
            }
            if !taken.insert(id.to_owned()) {
                return Err(wrong("id", format!("{id:?} is there twice")));
            }
        }
        given(&step["steps"], taken)?;
    }
    Ok(())
}

fn lay_out(
    steps: &Value,
    inside: &str,
    deep: usize,
    taken: &mut BTreeSet<String>,
    out: &mut Vec<Record>,
) -> Result<()> {
    let all = match steps {
        Value::Null => return Ok(()),
        Value::Array(all) => all,
        _ => return Err(wrong("steps", "are a list")),
    };
    let known = out.iter().filter(|record| record.kind == "step").count();
    if deep > DEEP + 1 || known + all.len() > STEPS {
        return Err(wrong(
            "steps",
            format!("are more than {STEPS}, or too deep in each other"),
        ));
    }
    for (pos, step) in all.iter().enumerate() {
        let mut fields = step
            .as_object()
            .cloned()
            .ok_or_else(|| wrong("steps", "are objects"))?;
        let inner = fields.remove("steps").unwrap_or_default();
        let id = match fields.remove("id") {
            Some(Value::String(id)) => id,
            _ => {
                let free = (1..)
                    .map(|n| format!("s{n}"))
                    .find(|id| !taken.contains(id));
                let free = free.unwrap_or_default();
                taken.insert(free.clone());
                free
            }
        };
        if let Some(title) = fields.remove("title").filter(|title| !title.is_null()) {
            let title = title
                .as_str()
                .ok_or_else(|| wrong("title", "is a text"))?
                .trim();
            if !title.is_empty() {
                out.push(Record::new("title", id.clone()).with("text", title));
            }
        }
        let mut record = Record::new("step", id.clone());
        record.fields = fields;
        let record = record.with("pos", pos as i64);
        out.push(match inside {
            "" => record,
            inside => record.with("inside", inside),
        });
        lay_out(&inner, &id, deep + 1, taken, out)?;
    }
    Ok(())
}

/// The other way: what is kept, the way people write it.
pub(crate) fn written(records: &[Record]) -> (Value, Value) {
    let start = records.iter().find(|record| record.kind == "start");
    let start = start.map_or(Value::Null, |start| Value::Object(start.fields.clone()));
    (start, steps_in(records, ""))
}

fn steps_in(records: &[Record], inside: &str) -> Value {
    let steps = records
        .iter()
        .filter(|r| r.kind == "step" && r.text("inside") == inside);
    let mut steps: Vec<_> = steps.collect();
    steps.sort_by_key(|step| step.number("pos").unwrap_or_default());
    let write = |step: &&Record| {
        let mut out = step.fields.clone();
        out.remove("pos");
        out.remove("inside");
        out.insert("id".into(), step.id.as_str().into());
        if let Some(title) = records
            .iter()
            .find(|it| it.kind == "title" && it.id == step.id)
        {
            out.insert("title".into(), title.text("text").into());
        }
        if step.text("does") == "for_each" {
            out.insert("steps".into(), steps_in(records, &step.id));
        }
        Value::Object(out)
    };
    steps.iter().map(write).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(start: Value, steps: Value) -> Result<Plan> {
        let plan = Plan::read(records(&start, &steps)?)?;
        plan.ok_or_else(|| Error::broken("nothing"))
    }

    fn mail() -> Value {
        json!({ "when": "happens", "at": "node:mail", "what": "added", "record": "message" })
    }

    #[test]
    fn steps_are_kept_flat_and_come_back_the_same() {
        let steps = json!([
            { "id": "s1", "title": "Write it down", "does": "call", "at": "node:bugs",
              "action": "add", "input": { "title": "{start.subject}" } },
            { "id": "all", "does": "for_each", "over": "{start.attached}", "steps": [
                { "id": "s2", "does": "create", "at": "node:inbox", "name": "{each.name}",
                  "file": "{each}" },
            ] },
            { "id": "s3", "does": "comment", "at": "{s1.ref}", "text": "{start|link}" },
        ]);
        let records = records(&mail(), &steps).unwrap();
        // The start, four steps, and one title.
        assert_eq!(records.len(), 6);
        assert_eq!(written(&records), (mail(), steps.clone()));
        let plan = read(mail(), steps).unwrap();
        assert_eq!(plan.steps[0].title, "Write it down");
        assert!(plan.wants_attached());
        let places = plan.places();
        let places: Vec<_> = places
            .iter()
            .map(|(at, writes)| (at.as_str(), *writes))
            .collect();
        let expected = [
            ("node:mail", false),
            ("node:bugs", true),
            ("node:inbox", true),
        ];
        assert_eq!(places, expected);
    }

    #[test]
    fn what_cannot_run_is_refused_when_it_is_written() {
        for (start, steps, about) in [
            (json!({ "when": "whenever" }), json!([]), "when"),
            (
                json!({ "when": "happens", "what": "added" }),
                json!([]),
                "at",
            ),
            (json!({ "when": "time" }), json!([]), "first"),
            (json!({ "zone": "Atlantis" }), json!([]), "zone"),
            (
                json!({}),
                json!([{ "does": "share", "at": "node:x" }]),
                "s1.does",
            ),
            (
                json!({}),
                json!([{ "does": "call", "at": "node:x" }]),
                "s1.action",
            ),
            (
                json!({}),
                json!([{ "does": "call", "at": "node:x", "action": "{start.what}" }]),
                "s1.action",
            ),
            // A step cannot use what comes after it, or is only known in another.
            (
                json!({}),
                json!([{ "does": "comment", "at": "{b.ref}", "text": "x" },
                       { "id": "b", "does": "trash", "at": "node:x" }]),
                "s1.at",
            ),
            (
                json!({}),
                json!([{ "does": "tell", "who": "dana", "text": "{each.name}" }]),
                "s1.text",
            ),
            (
                json!({}),
                json!([{ "does": "wait", "n": 0, "unit": "days" }]),
                "s1.n",
            ),
            (json!({}), json!([{ "does": "only_if" }]), "s1.only"),
            (
                json!({}),
                json!([{ "id": "A b", "does": "trash", "at": "node:x" }]),
                "id",
            ),
            (
                json!({}),
                json!([{ "id": "start", "does": "trash", "at": "node:x" }]),
                "id",
            ),
        ] {
            match read(start, steps.clone()) {
                Err(Error::BadInput { field, .. }) => assert_eq!(field, about, "{steps}"),
                other => panic!("{steps}: {other:?}"),
            }
        }
    }

    #[test]
    fn it_compares_the_way_people_mean_it() {
        for (what, is, than, expected) in [
            (json!("Invoice 12"), "has", json!("invoice"), true),
            (json!(["a@x.de", "B@x.de"]), "has", json!("b@x.de"), true),
            (json!(null), "has", json!("a"), false),
            (json!("a"), "has", json!(""), false),
            (json!("Done"), "is", json!("done"), true),
            (json!(null), "is", json!(false), true),
            (json!(2), "is", json!(2.0), true),
            (json!(12), "above", json!(9), true),
            (json!("12"), "above", json!(9), true),
            (json!("2026-12-24"), "below", json!("2026-12-25"), true),
            (json!(null), "below", json!(5), false),
            (json!("x"), "one_of", json!(["y", "X"]), true),
            (json!([]), "empty", json!(null), true),
            (json!(false), "filled", json!(null), true),
            (json!("report.PDF"), "ends", json!(".pdf"), true),
        ] {
            assert_eq!(compare(&what, is, &than), expected, "{what} {is} {than}");
        }
    }
}
