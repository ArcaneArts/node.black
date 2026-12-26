//! What an AI can do: a few tools for what it needs all the time, one that changes
//! a part of a text, and one for every other operation there is. All of them are
//! made from the one list, so a new operation or a new driver is there at once
//! and the list of tools stays the same.

use super::words::{self, Times};
use crate::door::Door;
use crate::kinds;
use base64::Engine;
use nbk_core::op::{Describe, Get, Kinds, Read, Shared, Write};
use nbk_core::{
    Answer, Body, Caller, Contents, Does, Error, Me, NodeId, OPERATIONS, Op, Operation, Page,
    Request, Result, ScreenShot, Target,
};
use nbk_driver::{FieldDef, Holds, Kind};
use serde_json::{Map, Value, json};
use std::io::Read as _;
use std::sync::LazyLock;

/// How much of a text comes at once, in bytes. About 8,000 words of an AI.
const PIECE: u64 = 32 << 10;
/// The largest piece it can ask for.
const LARGEST_PIECE: u64 = 128 << 10;
/// The largest text that a part of can be changed.
const LARGEST_TEXT: u64 = 8 << 20;
/// The largest picture that is shown, in bytes.
const LARGEST_PICTURE: u64 = 3 << 20;
/// How long a list is when nobody says.
const FEW: u64 = 50;

/// An operation that is a tool by itself.
struct Direct {
    name: &'static str,
    title: &'static str,
    op: &'static str,
    /// What an AI should know beyond what the list of operations says.
    hint: &'static str,
    /// Input that is of no use to an AI.
    without: &'static [&'static str],
}

const DIRECT: [Direct; 8] = [
    Direct {
        name: "node_list",
        title: "List",
        op: "list",
        hint: "Begin with `/` to see what there is for you.",
        without: &[],
    },
    Direct {
        name: "node_search",
        title: "Search",
        op: "search",
        hint: "",
        without: &["ahead"],
    },
    Direct {
        name: "node_read",
        title: "Read",
        op: "read",
        hint: "Long text comes in pieces, and the answer says how to go on.",
        without: &[],
    },
    Direct {
        name: "node_write",
        title: "Write",
        op: "write",
        hint: "To change a part of a text, use node_edit.",
        without: &["blob"],
    },
    Direct {
        name: "node_create",
        title: "Create",
        op: "create",
        hint: "`folder` is a kind as well. For the others, node_do with `kinds` lists them.",
        without: &["blob", "id"],
    },
    Direct {
        name: "node_describe",
        title: "Describe",
        op: "describe",
        hint: "",
        without: &[],
    },
    Direct {
        name: "node_query",
        title: "Query records",
        op: "query",
        hint: "node_describe says which types of record there are, and their fields.",
        without: &[],
    },
    Direct {
        name: "node_call",
        title: "Use an action",
        op: "call",
        hint: "This is how to add an event, send a message or change a row.",
        without: &[],
    },
];

const EDIT: &str = "node_edit";
const REST: &str = "node_do";

/// One tool.
#[derive(Clone, Copy)]
pub(super) enum Tool {
    /// One operation.
    Direct(&'static Operation),
    /// Changes a part of a text.
    Edit,
    /// Any operation, by name.
    Rest,
}

/// Something that did not work, with what was tried.
#[derive(Debug)]
pub(super) struct Wrong {
    pub(super) error: Error,
    pub(super) op: Option<&'static Operation>,
}

impl From<Error> for Wrong {
    fn from(error: Error) -> Self {
        Self { error, op: None }
    }
}

pub(super) fn find(name: &str) -> Option<Tool> {
    let direct = DIRECT.iter().find(|one| one.name == name);
    match name {
        EDIT => Some(Tool::Edit),
        REST => Some(Tool::Rest),
        _ => Operation::find(direct?.op).map(Tool::Direct),
    }
}

/// The tool for an operation, to tell an AI what to use.
pub(super) fn name_of(op: &Operation) -> &'static str {
    let direct = DIRECT.iter().find(|one| one.op == op.id);
    direct.map_or(REST, |one| one.name)
}

/// The operations that have no tool of their own.
fn others() -> impl Iterator<Item = &'static Operation> {
    let all = OPERATIONS.iter().copied();
    // Bytes in and events have no place in a message.
    let fits = |op: &&Operation| !matches!(op.body, Body::Events) && !op.id.starts_with("upload");
    all.filter(|op| name_of(op) == REST).filter(fits)
}

/// Every tool, as MCP describes them.
pub(super) fn list() -> &'static Value {
    static LIST: LazyLock<Value> = LazyLock::new(|| {
        let direct = DIRECT.iter().filter_map(|one| {
            let op = Operation::find(one.op)?;
            Some(json!({
                "name": one.name,
                "title": one.title,
                "description": format!("{} {}", op.about, one.hint).trim(),
                "inputSchema": schema(op, one.without),
                "annotations": hints(op.does),
            }))
        });
        let mut all: Vec<Value> = direct.collect();
        all.push(json!({
            "name": EDIT,
            "title": "Edit",
            "description": "Changes a part of a text, and leaves the rest as it is. \
                Every earlier version is kept.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "ref": { "type": "string", "description": "The file." },
                    "old": {
                        "type": "string",
                        "description": "The text to replace, exactly as it is there. With enough \
                            around it that it is there only once.",
                    },
                    "new": { "type": "string", "description": "What to put in its place." },
                    "all": {
                        "type": "boolean",
                        "description": "Replace it everywhere, and not only once.",
                    },
                },
                "required": ["ref", "old", "new"],
                "additionalProperties": false,
            },
            "annotations": hints(Does::Changes),
        }));
        let names: Vec<&str> = others().map(|op| op.id).collect();
        all.push(json!({
            "name": REST,
            "title": "Everything else",
            "description": format!(
                "Does anything else a person can do here: move and rename, the trash, history and \
                 undo, comments, links, access. Leave `input` out to learn what an operation does \
                 and takes. The operations are {}.",
                names.join(", "),
            ),
            "inputSchema": {
                "type": "object",
                "properties": {
                    "operation": { "type": "string", "enum": names },
                    "input": { "type": "object", "description": "What the operation takes." },
                },
                "required": ["operation"],
                "additionalProperties": false,
            },
            "annotations": hints(Does::Changes),
        }));
        Value::Array(all)
    });
    &LIST
}

/// What a program may tell its user before it lets an AI use a tool.
fn hints(does: Does) -> Value {
    match does {
        Does::Looks => json!({ "readOnlyHint": true, "openWorldHint": false }),
        // Nearly everything can be taken back. What cannot says so when it is
        // described.
        Does::Changes => json!({ "readOnlyHint": false, "destructiveHint": false }),
    }
}

/// Whether a field of an operation is a moment. The list says so in words, because
/// a schema has none for it.
fn is_moment(field: &Value) -> bool {
    let about = field.get("description").and_then(Value::as_str);
    let about = about.unwrap_or_default().split_whitespace();
    about
        .collect::<Vec<_>>()
        .join(" ")
        .contains("milliseconds since 1970")
}

/// The input of an operation, for an AI. It may write times the way people do.
pub(super) fn schema(op: &Operation, without: &[&str]) -> Value {
    let mut schema = op.input_schema();
    let Some(Value::Object(fields)) = schema.get_mut("properties") else {
        return schema;
    };
    fields.retain(|name, _| !without.contains(&name.as_str()));
    for field in fields.values_mut().filter(|field| is_moment(field)) {
        let about = field.get("description").and_then(Value::as_str);
        let about = about.unwrap_or_default().split_whitespace();
        let about = about.collect::<Vec<_>>().join(" ");
        let words = format!("{about} Or as {}.", words::A_TIME);
        *field = json!({ "type": ["string", "integer", "null"], "description": words });
    }
    // Only the type of record has to be there. We know the rest.
    if let Some(query) = schema.pointer_mut("/$defs/Query") {
        query["required"] = json!(["kind"]);
    }
    schema
}

/// Text for an AI.
fn say(text: impl Into<String>) -> Value {
    json!({ "type": "text", "text": text.into() })
}

/// Takes a field out of what an AI sent.
fn take<T: serde::de::DeserializeOwned>(input: &mut Map<String, Value>, name: &str) -> Result<T> {
    let value = input.remove(name).unwrap_or_default();
    let missing = value.is_null();
    serde_json::from_value(value).map_err(|e| match missing {
        true => Error::bad_input(name, "is missing"),
        false => Error::bad_input(name, e.to_string()),
    })
}

fn nothing_else(input: &Map<String, Value>) -> Result<()> {
    match input.keys().next() {
        Some(name) => Err(Error::bad_input(name, "is not something this takes")),
        None => Ok(()),
    }
}

impl Tool {
    pub(super) async fn call(
        self,
        door: &Door,
        caller: &Caller,
        me: &Me,
        mut input: Map<String, Value>,
    ) -> std::result::Result<Vec<Value>, Wrong> {
        let op = match self {
            Self::Edit => return Ok(vec![say(edit(door, caller, input).await?)]),
            Self::Direct(op) => op,
            Self::Rest => {
                let name: String = take(&mut input, "operation")?;
                let op = others().find(|op| op.id == name);
                // One that is a tool as well works here too.
                let op = op.or_else(|| Operation::find(&name).filter(|op| name_of(op) != REST));
                let op = op.ok_or_else(|| {
                    Error::bad_input("operation", format!("there is no operation {name} here"))
                })?;
                let inside = input.remove("input");
                nothing_else(&input)?;
                input = match inside {
                    Some(Value::Object(input)) => input,
                    None | Some(Value::Null) if crate::input::needs_some(op) => {
                        return Ok(vec![say(words::explain(op))]);
                    }
                    None | Some(Value::Null) => Map::new(),
                    Some(_) => return Err(Error::bad_input("input", "must be an object").into()),
                };
                op
            }
        };
        let done = run(door, caller, me, op, input).await;
        done.map_err(|error| Wrong {
            error,
            op: Some(op),
        })
    }
}

/// Does an operation, with an input and an answer that suit an AI.
async fn run(
    door: &Door,
    caller: &Caller,
    me: &Me,
    op: &'static Operation,
    mut input: Map<String, Value>,
) -> Result<Vec<Value>> {
    let top = me.top.r#ref.to_string();
    let at = input.get("ref").and_then(Value::as_str);
    if op.id == "list" && me.level.is_none() && at.is_some_and(|at| at == "/" || at == top) {
        return Ok(vec![say(places(door, caller, me).await?)]);
    }
    let schema = op.input_schema();
    let fields = schema.get("properties").and_then(Value::as_object);
    for (name, field) in fields.into_iter().flatten() {
        if let (true, Some(value)) = (is_moment(field), input.get_mut(name)) {
            words::read_moment(name, value)?;
        }
        // For a list it is how many. For a job it is how many seconds it may take.
        if name == "limit" && op.does == Does::Looks {
            let limit = input.entry("limit").or_insert(Value::Null);
            if limit.is_null() {
                *limit = FEW.into();
            }
        }
    }
    let times = match op.id {
        "call" => prepare_call(door, caller, &mut input).await?,
        "create" => prepare_create(door, caller, &mut input).await?,
        "query" | "tally" => prepare_query(door, caller, &mut input).await?,
        "get_record" | "merge" => of_node(door, caller, &input)
            .await
            .map_or_else(Times::default, |kind| Times::of(&kind)),
        _ => Times::default(),
    };
    let op = Op::parse(op.id, Value::Object(input))?;
    if let Op::Read(read) = op {
        return read_for(door, caller, read).await;
    }
    let answer = door.run(caller, Request::from(op)).await?;
    if let Answer::SeeScreen(shot) | Answer::UseScreen(shot) = answer {
        return Ok(screen(shot));
    }
    Ok(vec![say(words::answer(&answer, &times, &top))])
}

/// Where somebody can begin who cannot open the top: what they were given. Nearly
/// every avatar is one. Trying the top would only bother its Admins with a notice
/// that means nothing.
async fn places(door: &Door, caller: &Caller, me: &Me) -> Result<String> {
    let get = async |id: &NodeId| {
        let get = Get {
            r#ref: id.clone().into(),
        };
        nbk_core::ask(&*door.core, caller, get).await.ok()
    };
    let through = me.through.as_ref();
    let mut items = Vec::new();
    if let Some(only) = through.and_then(|through| through.limits.only.as_ref()) {
        for id in only {
            items.extend(get(id).await);
        }
    } else {
        items.extend(get(&me.user.id).await);
        let shared = Shared {
            after: None,
            limit: Some(200),
        };
        items.extend(nbk_core::ask(&*door.core, caller, shared).await?.items);
    }
    items.retain(|entry| entry.level.is_some());
    let list = Answer::List(Page { items, next: None });
    let top = me.top.r#ref.to_string();
    let list = words::answer(&list, &Times::default(), &top);
    Ok(format!(
        "You cannot open the top of the tree. This is what you were given, and your own folder \
         if you have one:\n{list}"
    ))
}

/// The kind of the node that something is about, with its records and actions.
/// Nothing if that cannot be found out. Then the operation itself says why.
async fn of_node(door: &Door, caller: &Caller, input: &Map<String, Value>) -> Option<Kind> {
    let mut at: Target = input.get("ref")?.as_str()?.parse().ok()?;
    if let Target::Ref(at) = &mut at {
        at.part = None;
    }
    let describe = Describe { r#ref: at };
    nbk_core::ask(&*door.core, caller, describe)
        .await
        .ok()?
        .kind
}

/// Turns the times in an input into what the core wants.
fn read_moments(fields: &[FieldDef], values: &mut Map<String, Value>) -> Result<()> {
    for field in fields {
        let Some(value) = values.get_mut(&field.id) else {
            continue;
        };
        match (&field.holds, value) {
            (Holds::Time, value) => words::read_moment(&field.id, value)?,
            (Holds::Many(one), Value::Array(all)) if **one == Holds::Time => {
                for value in all {
                    words::read_moment(&field.id, value)?;
                }
            }
            _ => {}
        }
    }
    Ok(())
}

async fn prepare_call(
    door: &Door,
    caller: &Caller,
    input: &mut Map<String, Value>,
) -> Result<Times> {
    let Some(kind) = of_node(door, caller, input).await else {
        return Ok(Times::default());
    };
    let action = input.get("action").and_then(Value::as_str);
    let action = action.and_then(|id| kind.actions.iter().find(|action| action.id == id));
    if let (Some(action), Some(Value::Object(values))) = (action, input.get_mut("input")) {
        read_moments(&action.input, values)?;
    }
    Ok(Times::of(&kind))
}

async fn prepare_create(
    door: &Door,
    caller: &Caller,
    input: &mut Map<String, Value>,
) -> Result<Times> {
    let wanted = input.get("kind").and_then(Value::as_str).map(str::to_owned);
    let (Some(wanted), Some(Value::Object(values))) = (wanted, input.get_mut("input")) else {
        return Ok(Times::default());
    };
    let kinds = nbk_core::ask(&*door.core, caller, Kinds {}).await?;
    let mut kinds = kinds.into_iter().flat_map(|manifest| manifest.kinds);
    let Some(kind) = kinds.find(|kind| kind.id == wanted) else {
        return Ok(Times::default());
    };
    read_moments(&kind.input, values)?;
    Ok(Times::of(&kind))
}

async fn prepare_query(
    door: &Door,
    caller: &Caller,
    input: &mut Map<String, Value>,
) -> Result<Times> {
    let kind = of_node(door, caller, input).await;
    let times = kind.as_ref().map(Times::of).unwrap_or_default();
    let Some(Value::Object(query)) = input.get_mut("query") else {
        return Ok(times);
    };
    for (name, usual) in [
        ("only", json!([])),
        ("sort", json!([])),
        ("after", Value::Null),
        ("limit", FEW.into()),
    ] {
        query.entry(name).or_insert(usual);
    }
    if let Some(only) = query.get_mut("only") {
        times.read_tests(only)?;
    }
    if let Some(after) = query.get_mut("after") {
        words::read_every_moment(after);
    }
    Ok(times)
}

/// Contents, as an AI can take them: text in pieces, and pictures that it can look
/// at.
async fn read_for(door: &Door, caller: &Caller, read: Read) -> Result<Vec<Value>> {
    let from = read.from.unwrap_or_default();
    let most = from.saturating_add(LARGEST_PIECE);
    let to = read.to.map_or(from + PIECE, |to| to.min(most));
    let whole = Read {
        from: None,
        to: None,
        ..read.clone()
    };
    let part = Read {
        from: Some(from),
        to: Some(to),
        ..read
    };
    let (contents, bytes) = take_in(door, caller, part, LARGEST_PIECE).await?;
    let size = contents.blob.as_ref().map(|blob| blob.bytes);
    let mime = kinds::of(&contents.name).mime;
    let seen = ["image/png", "image/jpeg", "image/gif", "image/webp"].contains(&mime);
    if seen && size.is_some_and(|size| size <= LARGEST_PICTURE) {
        let (_, bytes) = take_in(door, caller, whole, LARGEST_PICTURE).await?;
        let data = base64::engine::general_purpose::STANDARD.encode(bytes);
        let picture = json!({ "type": "image", "data": data, "mimeType": mime });
        return Ok(vec![say(contents.name), picture]);
    }
    // A piece can end in the middle of a letter, and begin in one if they counted
    // for themselves.
    let start = bytes.iter().take(3).take_while(|b| (**b as i8) < -64);
    let start = if from == 0 { 0 } else { start.count() };
    let bytes = &bytes[start..];
    let text = match std::str::from_utf8(bytes) {
        Ok(text) => Some(text),
        Err(e) if e.error_len().is_none() && e.valid_up_to() > 0 => {
            std::str::from_utf8(&bytes[..e.valid_up_to()]).ok()
        }
        Err(_) => None,
    };
    let Some(text) = text.filter(|text| !text.contains('\0')) else {
        let size = size.map(|size| format!(" of {}", words::size(size)));
        let what = format!("{} is a file{}", contents.name, size.unwrap_or_default());
        return Err(Error::unsupported(format!(
            "showing it as text. {what}, and no text ({mime})"
        )));
    };
    let start = from + start as u64;
    let end = start + text.len() as u64;
    let mut head = contents.name.clone();
    if let Some(rev) = contents.rev {
        head.push_str(&format!(", revision {rev}"));
    }
    match size {
        Some(size) if end < size => head.push_str(&format!(
            ". Bytes {start} to {end} of {size}. Go on with from: {end}."
        )),
        Some(_) if start > 0 => head.push_str(&format!(". From byte {start} to the end.")),
        Some(0) => head.push_str(". It is empty."),
        None if end >= to => {
            head.push_str(&format!(". There may be more. Go on with from: {end}."));
        }
        _ => head.push_str(". All of it."),
    }
    Ok(vec![say(head), say(text)])
}

/// A picture of a screen, to look at and not to read.
fn screen(shot: ScreenShot) -> Vec<Value> {
    let ScreenShot {
        screens,
        screen,
        width,
        height,
        picture,
        lacks,
    } = shot;
    let name = screens.get(screen).cloned().unwrap_or_default();
    let mut head = format!("{name}, {width} by {height} dots.");
    if screens.len() > 1 {
        let all = screens.iter().enumerate();
        let all: Vec<_> = all.map(|(i, name)| format!("{i} is {name}")).collect();
        head.push_str(&format!(" The screens: {}.", all.join(", ")));
    }
    if let Some(lacks) = lacks {
        head.push_str(&format!(" {lacks}."));
    }
    let picture = json!({ "type": "image", "data": picture, "mimeType": "image/png" });
    vec![say(head), picture]
}

/// Reads contents into memory, up to a size.
async fn take_in(
    door: &Door,
    caller: &Caller,
    read: Read,
    most: u64,
) -> Result<(Contents, Vec<u8>)> {
    let (contents, bytes) = door.open(caller, read).await?;
    let all = crate::wait(move || {
        let mut all = Vec::new();
        bytes.take(most).read_to_end(&mut all).map(|_| all)
    });
    let all = all.await?;
    let all = all.map_err(|e| Error::broken(format!("reading stopped: {e}")))?;
    Ok((contents, all))
}

/// Replaces a part of a text, and says what was done. If somebody else saves the
/// file at the same moment, it looks again.
async fn edit(door: &Door, caller: &Caller, mut input: Map<String, Value>) -> Result<String> {
    let at: Target = take(&mut input, "ref")?;
    let old: String = take(&mut input, "old")?;
    let new: String = take(&mut input, "new")?;
    let all: Option<bool> = take(&mut input, "all")?;
    nothing_else(&input)?;
    if old.is_empty() {
        return Err(Error::bad_input("old", "must have some text in it"));
    }
    let mut tries = 0;
    loop {
        let read = Read {
            r#ref: at.clone(),
            rev: None,
            blob: None,
            r#as: None,
            from: None,
            to: None,
        };
        let (contents, bytes) = take_in(door, caller, read, LARGEST_TEXT + 1).await?;
        let name = contents.name;
        if bytes.len() as u64 > LARGEST_TEXT {
            let what = format!("editing {name}, because it is larger than 8 MB");
            return Err(Error::unsupported(what));
        }
        let text = String::from_utf8(bytes)
            .map_err(|_| Error::unsupported(format!("editing {name}, because it is no text")))?;
        // A file from Windows ends its lines in another way, which nobody sees.
        let windows = !old.contains('\r') && !text.contains(&old) && text.contains("\r\n");
        let ends = |text: &str| match windows {
            true => text.replace('\n', "\r\n"),
            false => text.to_owned(),
        };
        let (old, new) = (ends(&old), ends(&new));
        let times = text.matches(&old).count();
        if times == 0 {
            let why = format!(
                "is not in {name}. Read it again, and send the text exactly as it is there"
            );
            return Err(Error::bad_input("old", why));
        }
        if times > 1 && all != Some(true) {
            let why = format!(
                "is in {name} {times} times. Send more of what is around it, or `all` to replace every one"
            );
            return Err(Error::bad_input("old", why));
        }
        let write = Write {
            r#ref: at.clone(),
            text: Some(text.replace(&old, &new)),
            blob: None,
            base: contents.rev,
        };
        match door.run(caller, Request::from(Op::from(write))).await {
            Ok(Answer::Write(entry)) => {
                let rev = entry.rev.unwrap_or_default();
                let places = match times {
                    1 => "one place".to_owned(),
                    times => format!("{times} places"),
                };
                return Ok(format!(
                    "Changed {places} in {name}. It is revision {rev} now."
                ));
            }
            Err(Error::Conflict { .. }) if tries < 3 => tries += 1,
            Err(e) => return Err(e),
            Ok(_) => return Err(Error::broken("writing got the answer of something else")),
        }
    }
}
