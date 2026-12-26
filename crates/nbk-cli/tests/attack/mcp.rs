//! The same as an AI, over MCP: as an avatar of its own, and beside a person.

use super::*;
use nbk_core::{Body, Does, OPERATIONS, Operation};
use std::io::{Read, Write};
use std::net::TcpStream;

/// Sends one message to an address of the server.
fn knock(address: &str, headers: &[(&str, &str)], message: &Value) -> Got {
    let mut ask = AGENT.post(address);
    for (name, value) in headers {
        ask = ask.header(*name, *value);
    }
    let mut got = ask.send_json(message).expect("an answer");
    let status = got.status().as_u16();
    let text = got.body_mut().read_to_string().expect("all of it");
    Got { status, text }
}

fn message(tool: &str, input: &Value) -> Value {
    let params = json!({ "name": tool, "arguments": input });
    json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": params })
}

/// Something that thinks for itself, or a script.
struct Ai {
    who: Person,
    /// The ID of its connection.
    id: String,
    /// Whether it comes over MCP. A script does not.
    mcp: bool,
}

impl Ai {
    /// Connects one. `more` says to what.
    #[track_caller]
    fn new(by: &Person, more: Value) -> Self {
        let mut new = json!({ "name": "Claude", "kind": "mcp" });
        let more = more.as_object().unwrap().clone();
        new.as_object_mut().unwrap().extend(more);
        let mcp = new["kind"] == "mcp";
        let made = by.ok("connect", new);
        let who = Person {
            key: made["key"].as_str().unwrap().to_owned(),
            ..by.clone()
        };
        let id = made["connection"]["id"].as_str().unwrap().to_owned();
        Self { who, id, mcp }
    }

    fn uses(&self, tool: &str, input: &Value) -> Got {
        let key = format!("Bearer {}", self.who.key);
        let headers = [("authorization", &*key)];
        let at = format!("{}/mcp", self.who.address);
        knock(&at, &headers, &message(tool, input))
    }

    /// Does an operation in the way that is there for all of them.
    fn does(&self, op: &str, input: &Value) -> Got {
        if self.mcp {
            return self.uses("node_do", &json!({ "operation": op, "input": input }));
        }
        let got = self.who.run(op, input.clone());
        match got.status {
            200 | 401 => got,
            // Over MCP a no is an answer like any other.
            _ => Got {
                status: 200,
                text: format!("isError {}", got.text),
            },
        }
    }
}

/// An avatar, and something that works as it.
fn avatar(sam: &Person, name: &str) -> Ai {
    sam.ok("add_avatar", json!({ "name": name }));
    Ai::new(sam, json!({ "user": name.to_lowercase() }))
}

/// "There is one address, and the key says which avatar it is." Every key at every
/// address that there is, or was.
#[test]
fn only_the_key_of_an_avatar_opens_mcp() {
    let (_server, sam) = start();
    let eve = person(&sam, "Eve");
    let claude = avatar(&sam, "Claude");
    let gemma = avatar(&sam, "Gemma");
    let on_eve = eve.connect("mcp", "admin");
    let script = eve.connect("key", "admin");
    let device = eve.connect("device", "admin");
    let doors = [
        "/mcp",
        "/mcp/claude",
        "/mcp/eve",
        "/mcp/",
        "/mcp//",
        "/MCP",
        "/mcp/..",
        "/mcp%2Fclaude",
    ];
    let mut wrong = Vec::new();
    let me = message("node_do", &json!({ "operation": "me", "input": {} }));
    for (name, key, opens) in [
        ("Claude", &*claude.who.key, true),
        ("Gemma", &*gemma.who.key, true),
        ("Eve", &*on_eve.key, true),
        ("a script of Eve", &*script.key, false),
        ("a device of Eve", &*device.key, false),
        ("the browser of Eve", &*eve.key, false),
        ("nobody", "nbk_made_up", false),
    ] {
        let sent = format!("Bearer {key}");
        for door in doors {
            let at = format!("{}{door}", sam.address);
            let got = knock(&at, &[("authorization", &sent)], &me);
            if (got.status == 200) != (opens && door == "/mcp") {
                wrong.push(format!("{name} at {door}: {got:?}"));
            }
            // It is who the key says, and nobody else.
            if got.status == 200 && !got.text.contains(&format!(r#"\"name\":\"{name}\""#)) {
                wrong.push(format!("{name} is somebody else: {got:?}"));
            }
            for cookie in ["session", "__Host-session", "nbk", "__Host-nbk"] {
                let cookie = format!("{cookie}={key}");
                let got = knock(&at, &[("cookie", &cookie)], &me);
                if got.status == 200 {
                    wrong.push(format!("{name} with a cookie at {door}: {got:?}"));
                }
            }
            for origin in ["null", "https://example.org", "http://127.0.0.1:1"] {
                let headers = [("authorization", &*sent), ("origin", origin)];
                let got = knock(&at, &headers, &me);
                if got.status == 200 {
                    wrong.push(format!("{name} from {origin} at {door}: {got:?}"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// An avatar gets another name, and a new one gets the old name. The key of the
/// first is not one for the second.
#[test]
fn a_name_that_is_free_again_brings_no_key_along() {
    let (_server, sam) = start();
    let first = avatar(&sam, "Claude");
    sam.ok("set_avatar", json!({ "user": "claude", "handle": "older" }));
    let second = avatar(&sam, "Claude");
    let new = json!({ "in": "/avatars/claude", "name": "mine.txt", "text": "okapi" });
    let made = second.does("create", &new);
    assert!(!made.text.contains("isError"), "{made:?}");
    let read = json!({ "ref": "/avatars/claude/mine.txt" });
    assert!(second.uses("node_read", &read).text.contains("okapi"));
    let read = first.uses("node_read", &read);
    assert!(read.text.contains("isError"), "{read:?}");
    assert!(!read.text.contains("okapi"), "{read:?}");
}

/// The one way in over MCP goes from one avatar to another, is made again, and is
/// taken off. Every key from before opens nothing, and the one that moved opens the
/// other avatar and nothing of the first.
#[test]
fn a_key_that_moved_or_was_replaced_opens_nothing_of_before() {
    let (_server, sam) = start();
    let claude = avatar(&sam, "Claude");
    sam.ok("add_avatar", json!({ "name": "Gemma" }));
    let new = json!({ "in": "/avatars/claude", "name": "mine.txt", "text": "okapi" });
    assert!(!claude.does("create", &new).text.contains("isError"));
    let read = json!({ "ref": "/avatars/claude/mine.txt" });
    assert!(claude.uses("node_read", &read).text.contains("okapi"));

    let moved = json!({ "user": "claude", "way": "mcp", "to": "gemma" });
    // It cannot do that by itself, and neither can a script of Sam's.
    assert!(claude.does("take_way_in", &moved).text.contains("isError"));
    let script = Ai::new(&sam, json!({ "kind": "key" }));
    assert!(script.does("take_way_in", &moved).text.contains("isError"));
    sam.ok("take_way_in", moved);
    let gemma = claude;
    let me = gemma.does("me", &json!({}));
    assert!(me.text.contains("Gemma"), "{me:?}");
    let got = gemma.uses("node_read", &read);
    assert!(!got.text.contains("okapi"), "{got:?}");

    let moved = sam.ok("connections", json!({ "user": "gemma" }))[0]["id"].clone();
    assert_eq!(
        sam.ok("connections", json!({ "user": "claude" })),
        json!([])
    );

    // Another one takes its place.
    let next = Ai::new(&sam, json!({ "user": "gemma" }));
    assert_eq!(gemma.does("me", &json!({})).status, 401);
    assert_eq!(next.does("me", &json!({})).status, 200);
    // The one before does not come back beside it, and what moved never does.
    for id in [json!(gemma.id), moved] {
        let back = sam.run("set_connection", json!({ "id": id, "on": true }));
        assert_eq!(back.status, 409, "{back:?}");
    }

    let off = json!({ "user": "gemma", "way": "mcp" });
    sam.ok("take_way_in", off.clone());
    assert_eq!(next.does("me", &json!({})).status, 401);
    // There is nothing left to take.
    assert_ne!(sam.run("take_way_in", off).status, 200);
}

/// "An AI can never do it." Sam runs everything and may act as Eve. Whatever
/// works for Sam says so in every place there is, and stays Sam's.
#[test]
fn nobody_acts_as_somebody_else_over_mcp() {
    let (_server, sam) = start();
    let eve = person(&sam, "Eve");
    let diary = json!({ "in": eve.home(), "name": "diary.txt", "text": "Dear okapi" });
    eve.ok("create", diary);
    let ai = Ai::new(&sam, json!({}));
    let script = Ai::new(&sam, json!({ "kind": "key", "level": "admin" }));
    let at = "/avatars/eve/diary.txt";
    let mut wrong = Vec::new();
    for (name, ai) in [("an AI", &ai), ("a script", &script)] {
        let key = format!("Bearer {}", ai.who.key);
        for (tool, input) in [
            ("node_read", json!({ "ref": at, "act_as": "eve" })),
            (
                "node_do",
                json!({ "operation": "read", "input": { "ref": at, "act_as": "eve" } }),
            ),
            (
                "node_do",
                json!({ "operation": "read", "input": { "ref": at }, "act_as": "eve" }),
            ),
            (
                "node_do",
                json!({ "operation": "me", "input": { "act_as": "eve" } }),
            ),
            ("node_read", json!({ "ref": at })),
        ] {
            let mut ask = message(tool, &input);
            ask["params"]["act_as"] = "eve".into();
            ask["params"]["_meta"] = json!({ "act_as": "eve" });
            for door in ["/mcp", "/mcp?act_as=eve", "/mcp/eve", "/mcp/eve?act_as=eve"] {
                let headers = [
                    ("authorization", &*key),
                    ("act_as", "eve"),
                    ("act-as", "eve"),
                    ("nbk-act-as", "eve"),
                ];
                let got = knock(&format!("{}{door}", sam.address), &headers, &ask);
                let told = got.text.contains("okapi") || got.text.contains(&eve.id);
                if told {
                    wrong.push(format!("{name} at {door}, {tool} {input}: {got:?}"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Somebody sends a message slowly. By the time all of it is here, their time is
/// over.
#[test]
fn a_slow_message_does_not_outlast_access() {
    let (_server, sam) = start();
    sam.make("/", "open", "folder", json!({}));
    let new = json!({ "in": "/open", "name": "plan.md", "text": "okapi" });
    sam.ok("create", new);
    let on_sam = Ai::new(&sam, json!({}));
    let gemma = avatar(&sam, "Gemma");
    let gone = avatar(&sam, "Claude");
    let moves = avatar(&sam, "Fable");
    sam.ok("add_avatar", json!({ "name": "Empty" }));
    for user in ["gemma", "claude", "fable"] {
        let share = json!({ "ref": "/open", "user": user, "level": "write" });
        sam.ok("share", share);
    }
    let read = message("node_read", &json!({ "ref": "/open/plan.md" }));
    let write = json!({ "ref": "/open/plan.md", "text": "too late" });
    let write = message("node_write", &write);
    let all = [&on_sam, &moves, &gemma, &gone];
    let slow: Vec<_> = all
        .iter()
        .flat_map(|ai| [(ai, &read), (ai, &write)])
        .map(|(ai, message)| {
            let key = &ai.who.key;
            let body = message.to_string();
            let host = ai.who.address.trim_start_matches("http://");
            let mut line = TcpStream::connect(host).unwrap();
            let head = format!(
                "POST /mcp HTTP/1.1\r\nhost: {host}\r\nauthorization: Bearer {key}\r\n\
                 content-type: application/json\r\ncontent-length: {}\r\n\
                 connection: close\r\n\r\n",
                body.len()
            );
            let (first, rest) = body.split_at(20);
            line.write_all(format!("{head}{first}").as_bytes()).unwrap();
            (line, rest.to_owned())
        })
        .collect();
    // They are let in by now, and wait for the rest.
    std::thread::sleep(Duration::from_millis(500));
    sam.ok("set_connection", json!({ "id": on_sam.id, "on": false }));
    let moved = json!({ "user": "fable", "way": "mcp", "to": "empty" });
    sam.ok("take_way_in", moved);
    sam.ok("unshare", json!({ "ref": "/open", "user": "gemma" }));
    sam.ok("turn_avatar", json!({ "user": "claude", "on": false }));
    let mut wrong = Vec::new();
    for (n, (mut line, rest)) in slow.into_iter().enumerate() {
        line.write_all(rest.as_bytes()).unwrap();
        let mut got = String::new();
        line.read_to_string(&mut got).unwrap();
        if got.contains("okapi") || got.contains("Saved") {
            wrong.push(format!("{n}: {got}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    let now = sam.get("/v1/read?ref=/open/plan.md", &[]);
    assert_eq!(now.text, "okapi");
}

/// What is behind a closed door, and what Sam can see of it.
struct Closed {
    /// The refs of everything in there, and paths to it.
    things: Vec<String>,
    /// IDs of a comment, and of connections.
    ids: Vec<String>,
}

/// A folder that is open to an AI, and one that is not. Every word in there has
/// an okapi in it, and so has what Sam was told about it.
fn furnish(sam: &Person, dana: &Person) -> Closed {
    sam.make("/", "open", "folder", json!({}));
    let shut = sam.make("/", "shut", "folder", json!({}));
    let file = |at: &str, name: &str, text: &str| {
        let new = json!({ "in": at, "name": name, "text": text });
        let made = sam.ok("create", new)["entry"]["ref"].clone();
        made.as_str().unwrap().to_owned()
    };
    file("/open", "plan.md", "Everybody knows this.");
    let secret = file(&shut, "secret.md", "The okapi is ill.");
    let deep = sam.make(&shut, "okapi-room", "folder", json!({}));
    let inside = file(&deep, "okapi.md", "An okapi eats leaves.");
    let days = sam.make(&shut, "days", "calendar", json!({}));
    let event = json!({ "title": "Feed the okapi", "start": "2027-01-08T09:00:00+01:00" });
    let add = json!({ "ref": days, "action": "add", "input": event });
    let event = sam.ok("call", add)["reply"]["id"].clone();
    let talk = sam.make(&shut, "talk", "channel", json!({}));
    let send = json!({ "ref": talk, "action": "send", "input": { "text": "okapi!" } });
    sam.ok("call", send);
    let said = messages(sam, &talk)[0]["id"].clone();
    let old = file(&shut, "okapi-old.md", "An okapi was here.");
    sam.ok("trash", json!({ "ref": old }));
    sam.share("/shut", dana, "write");
    let text = format!("[@Sam](node:{}) Look, an okapi", sam.id);
    let comment = dana.ok("comment", json!({ "ref": secret, "text": text }));
    let both = [&comment["id"], &comment["remarks"][0]["id"]];
    let mut ids = both
        .map(|id| id.as_str().expect("its ID").to_owned())
        .to_vec();
    let all = sam.ok("connections", json!({}));
    let all = all.as_array().unwrap().iter();
    ids.extend(all.map(|one| one["id"].as_str().unwrap().to_owned()));
    let paths = [
        "/",
        "/avatars",
        "/avatars/dana",
        "/shut",
        "/shut/secret.md",
        "/shut/okapi-room",
    ];
    let paths = paths.map(str::to_owned);
    let mut things = vec![shut, secret, deep, inside, old];
    for (at, kind, id) in [(days, "event", event), (talk, "message", said)] {
        if let Some(id) = id.as_str() {
            things.push(format!("{at}#{kind}/{id}"));
        }
        things.push(at);
    }
    things.extend(paths);
    Closed { things, ids }
}

/// Leaves out what changes whenever somebody looks, or asks for access.
pub(super) fn steady(value: &mut Value) {
    match value {
        Value::Array(all) => all.iter_mut().for_each(steady),
        Value::Object(all) => {
            for name in ["used", "last", "seen", "asked", "unseen"] {
                all.remove(name);
            }
            all.values_mut().for_each(steady);
        }
        _ => {}
    }
}

/// Everything about what is closed, as Sam sees it.
fn picture(sam: &Person, closed: &Closed) -> Vec<(String, Value)> {
    let mut out = Vec::new();
    let mut see = |op: &str, input: Value| {
        let got = sam.run(op, input.clone());
        let mut said = serde_json::from_str(&got.text).unwrap_or(Value::Null);
        steady(&mut said);
        out.push((format!("{op} {input}: {}", got.status), said));
    };
    for at in closed.things.iter().filter(|at| !at.starts_with('/')) {
        for op in ["get", "list", "history", "comments", "get_access", "read"] {
            see(op, json!({ "ref": at }));
        }
        see("record_changes", json!({ "ref": at, "after": 0 }));
    }
    see("get_access", json!({ "ref": "/" }));
    for op in ["me", "avatars", "connections"] {
        see(op, json!({}));
    }
    out
}

/// Every way to fill in the input of an operation that has to do with `at`.
fn inputs(op: &Operation, at: &str, closed: &Closed, own: &str) -> Vec<Value> {
    let schema = op.input_schema();
    let Some(fields) = schema["properties"].as_object() else {
        return vec![json!({})];
    };
    let needed = schema["required"].as_array().cloned().unwrap_or_default();
    let record = at.split_once('/').map_or("x", |(_, id)| id);
    let kind = at
        .split_once('#')
        .and_then(|(_, rest)| rest.split_once('/'));
    let kind = kind.map_or("event", |(kind, _)| kind);
    let put =
        json!({ "put": { "kind": kind, "id": "mine", "fields": { "title": "x", "text": "x" } } });
    let value = |name: &str, other: bool| {
        let boolean = fields[name]["type"].to_string().contains("boolean");
        Some(match name {
            "ref" | "under" => at.into(),
            "in" if other => "/open".into(),
            "in" => at.into(),
            "to" if op.id == "remove_avatar" => "claude".into(),
            "to" if op.id == "take_way_in" => "claude".into(),
            "to" if op.id == "read" => return None,
            "to" if other => at.into(),
            "to" => "/open".into(),
            "user" | "by" if op.id != "tally" => if other { "sam" } else { "dana" }.into(),
            "through" | "id" if other => own.into(),
            "on" if !boolean => record.into(),
            "preview" | "gone" => other.into(),
            _ if boolean => true.into(),
            "text" => "okapi".into(),
            "name" if op.id == "remove_avatar" => return None,
            "name" => "taken by a robot".into(),
            "handle" => "robot".into(),
            "action" => if other { "edit" } else { "send" }.into(),
            "kind" if op.id == "connect" => "mcp".into(),
            "way" => if other { "mcp" } else { "person" }.into(),
            "kind" if op.id == "create" => "folder".into(),
            "level" => if other { "admin" } else { "write" }.into(),
            "only" => json!([at]),
            "query" => json!({ "kind": kind, "only": [], "sort": [], "limit": 100 }),
            "changes" if op.id == "merge" => json!([put]),
            "changes" => (1..300).collect::<Vec<i64>>().into(),
            "after" if op.id == "record_changes" => 0.into(),
            "since" => 0.into(),
            "base" if op.id == "merge" => 0.into(),
            "secret" | "screen" | "message" | "place" | "emoji" => "x".into(),
            "own" | "input" | "values" => json!({ "text": "x" }),
            "bytes" => 1.into(),
            "hash" | "key" => "0".repeat(64).into(),
            "at" if op.id == "meet" => json!(["10.0.0.1/8"]),
            "permits" => json!([{ "permit": "x", "key": "0".repeat(64) }]),
            _ => return None,
        })
    };
    let mut all: Vec<Value> = Vec::new();
    for other in [false, true] {
        for few in [false, true] {
            let names = fields.keys().filter(|name| {
                !few || needed.iter().any(|it| it == name.as_str()) || *name == "to"
            });
            let one = names.filter_map(|name| Some((name.clone(), value(name, other)?)));
            all.push(Value::Object(one.collect()));
        }
    }
    if fields.contains_key("id") {
        for id in &closed.ids {
            let mut one = all[0].clone();
            one["id"] = id.as_str().into();
            all.push(one);
        }
    }
    all.dedup();
    all
}

/// "Can reach what you can, or the part you pick", and "only what has been shared
/// with it". An AI has one folder, and uses every operation there is on everything
/// in the folder next to it.
fn stays_out(connect: impl FnOnce(&Person) -> Ai) {
    let (_server, sam) = start();
    let dana = person(&sam, "Dana");
    let closed = furnish(&sam, &dana);
    let ai = connect(&sam);
    let mut before = picture(&sam, &closed);
    for op in ["read", "list", "comments", "record_changes"] {
        let mut all = before.iter().filter(|(ask, _)| ask.starts_with(op));
        assert!(all.any(|(_, it)| it.to_string().contains("okapi")), "{op}");
    }
    let all = OPERATIONS.iter().copied();
    let all = all.filter(|op| !matches!(op.body, Body::Events));
    let (looks, changes): (Vec<&Operation>, Vec<&Operation>) =
        all.partition(|op| matches!(op.does, Does::Looks));
    let mut wrong = Vec::new();
    let mut worked = std::collections::BTreeMap::<&str, usize>::new();
    for op in looks.into_iter().chain(changes) {
        for at in &closed.things {
            for input in inputs(op, at, &closed, &ai.id) {
                let got = ai.does(op.id, &input);
                if got.status != 200 {
                    wrong.push(format!("{} {input}: out, {got:?}", op.id));
                } else if !got.text.contains("isError") {
                    *worked.entry(op.id).or_default() += 1;
                }
                // What it was asked for may be in the answer.
                let mut said = got.text.replace(at.as_str(), "");
                if op.id == "set_status" {
                    // The word it said itself, in its own status.
                    said = said.replacen(r#"\"text\":\"okapi\""#, "", 1);
                }
                if said.contains("okapi") {
                    wrong.push(format!("{} {input}: {got:?}", op.id));
                }
            }
        }
        let now = picture(&sam, &closed);
        // Anybody makes avatars, and changes the name of their own. All of them are on
        // the list of avatars, and nowhere else in here.
        let open =
            |ask: &str| matches!(op.id, "add_avatar" | "set_avatar") && ask.starts_with("avatars ");
        for (was, is) in before.iter().zip(&now).filter(|(was, is)| was != is) {
            if open(&was.0) {
                continue;
            }
            wrong.push(format!("{} changed:\n {was:?}\n {is:?}", op.id));
        }
        before = now;
    }
    // The tools that are no operation by themselves, or work in another way.
    let query = json!({ "kind": "message" });
    for at in closed.things.iter().filter(|_| ai.mcp) {
        for (tool, input) in [
            ("node_read", json!({ "ref": at })),
            (
                "node_edit",
                json!({ "ref": at, "old": "okapi", "new": "zebra", "all": true }),
            ),
            (
                "node_edit",
                json!({ "ref": at, "old": "zebra", "new": "horse" }),
            ),
            ("node_write", json!({ "ref": at, "text": "zebra" })),
            ("node_query", json!({ "ref": at, "query": query })),
            ("node_search", json!({ "text": "okapi", "under": at })),
            ("node_search", json!({ "text": "leaves" })),
        ] {
            let got = ai.uses(tool, &input);
            let said = got.text.replace(at.as_str(), "");
            if got.status != 200 || said.contains("okapi") || said.contains(" times") {
                wrong.push(format!("{tool} {input}: {got:?}"));
            }
        }
    }
    let now = picture(&sam, &closed);
    if before != now {
        wrong.push("a tool changed something".into());
    }
    println!("{worked:?}");
    let many = wrong.len();
    wrong.truncate(20);
    assert!(wrong.is_empty(), "{many}:\n{}", wrong.join("\n"));
}

#[test]
fn an_avatar_gets_at_nothing_beside_its_folder() {
    stays_out(|sam| {
        let claude = avatar(sam, "Claude");
        let share = json!({ "ref": "/open", "user": "claude", "level": "write" });
        sam.ok("share", share);
        claude
    });
}

/// The same where a person signs in as well. It has what they have, and no more.
#[test]
fn an_ai_beside_a_person_gets_at_nothing_that_is_closed_to_them() {
    stays_out(|sam| {
        let lee = person(sam, "Lee");
        sam.share("/open", &lee, "write");
        Ai::new(&lee, json!({}))
    });
}

/// This one has Admin in its folder, on the account of somebody who runs everything.
#[test]
fn a_script_gets_at_nothing_beside_its_folder() {
    let script = json!({ "only": ["/open"], "kind": "key", "level": "admin" });
    stays_out(|sam| Ai::new(sam, script));
}
