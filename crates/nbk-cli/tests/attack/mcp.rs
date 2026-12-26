//! The same as an AI, over MCP: on somebody's account, and as an avatar.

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

/// Something that thinks for itself, at its address.
struct Ai {
    who: Person,
    at: &'static str,
    /// The ID of its connection.
    id: String,
}

impl Ai {
    /// Connects one. `more` says to what.
    #[track_caller]
    fn new(sam: &Person, at: &'static str, more: Value) -> Self {
        let mut new = json!({ "name": "Claude", "kind": "ai", "level": "write" });
        let more = more.as_object().unwrap().clone();
        new.as_object_mut().unwrap().extend(more);
        let made = sam.ok("connect", new);
        let who = Person {
            key: made["key"].as_str().unwrap().to_owned(),
            ..sam.clone()
        };
        let id = made["connection"]["id"].as_str().unwrap().to_owned();
        Self { who, at, id }
    }

    fn uses(&self, tool: &str, input: &Value) -> Got {
        let key = format!("Bearer {}", self.who.key);
        let headers = [("authorization", &*key)];
        let at = format!("{}{}", self.who.address, self.at);
        knock(&at, &headers, &message(tool, input))
    }

    /// Does an operation in the way that is there for all of them.
    fn does(&self, op: &str, input: &Value) -> Got {
        self.uses("node_do", &json!({ "operation": op, "input": input }))
    }
}

/// An avatar, and something that works as it.
fn avatar(sam: &Person, name: &str, at: &'static str) -> Ai {
    sam.ok("add_user", json!({ "name": name, "avatar": true }));
    Ai::new(sam, at, json!({ "user": name.to_lowercase() }))
}

/// "A key works at its own address only. A browser's cookie counts at none of
/// them." Every key at every address.
#[test]
fn a_key_opens_only_its_own_address() {
    let (_server, sam) = start();
    let eve = person(&sam, "Eve");
    let claude = avatar(&sam, "Claude", "/mcp/claude");
    let gemma = avatar(&sam, "Gemma", "/mcp/gemma");
    let ids = sam.ok("users", json!({}));
    let id = |handle: &str| {
        let mut all = ids["items"].as_array().unwrap().iter();
        let one = all.find(|one| one["handle"] == handle).unwrap();
        format!("/mcp/{}", one["id"].as_str().unwrap())
    };
    let on_eve = eve.connect("ai", "write");
    let device = eve.connect("device", "write");
    let (claude_id, gemma_id, eve_id) = (id("claude"), id("gemma"), id("eve"));
    let doors = [
        "/mcp",
        "/mcp/claude",
        "/mcp/CLAUDE",
        "/mcp/%63laude",
        &claude_id,
        "/mcp/gemma",
        &gemma_id,
        "/mcp/eve",
        &eve_id,
        "/mcp/",
        "/mcp//",
        "/mcp/claude/../gemma",
        "/mcp/claude%2Fgemma",
        "/mcp/nobody",
    ];
    let its_own: [(&str, &str, &[&str]); 6] = [
        ("Claude", &claude.who.key, &doors[1..5]),
        ("Gemma", &gemma.who.key, &["/mcp/gemma", &gemma_id]),
        ("an AI of Eve", &on_eve.key, &["/mcp"]),
        ("a device of Eve", &device.key, &[]),
        ("the browser of Eve", &eve.key, &[]),
        ("nobody", "nbk_made_up", &[]),
    ];
    let mut wrong = Vec::new();
    let me = message("node_do", &json!({ "operation": "me", "input": {} }));
    for (name, key, own) in its_own {
        let sent = format!("Bearer {key}");
        for door in doors {
            let at = format!("{}{door}", sam.address);
            let got = knock(&at, &[("authorization", &sent)], &me);
            if (got.status == 200) != own.contains(&door) {
                wrong.push(format!("{name} at {door}: {got:?}"));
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
    let first = avatar(&sam, "Claude", "/mcp/claude");
    sam.ok("set_user", json!({ "user": "claude", "handle": "older" }));
    let second = avatar(&sam, "Claude", "/mcp/claude");
    let new = json!({ "in": "/users/claude", "name": "mine.txt", "text": "okapi" });
    let made = second.does("create", &new);
    assert!(!made.text.contains("isError"), "{made:?}");
    let read = first.uses("node_read", &json!({ "ref": "/users/claude/mine.txt" }));
    assert_eq!(read.status, 401, "{read:?}");
    let old = Ai {
        at: "/mcp/older",
        ..first
    };
    let read = old.uses("node_read", &json!({ "ref": "/users/claude/mine.txt" }));
    assert!(!read.text.contains("okapi"), "{read:?}");
}

/// "An AI can never do it." Sam runs everything and may act as Eve. Whatever
/// works for Sam says so in every place there is, and stays Sam's.
#[test]
fn nobody_acts_as_somebody_else_over_mcp() {
    let (_server, sam) = start();
    let eve = person(&sam, "Eve");
    let diary = json!({ "in": eve.home(), "name": "diary.txt", "text": "Dear okapi" });
    eve.ok("create", diary);
    let ai = Ai::new(&sam, "/mcp", json!({}));
    let script = Ai::new(&sam, "/mcp", json!({ "kind": "key", "level": "admin" }));
    let at = "/users/eve/diary.txt";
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
    sam.ok("add_user", json!({ "name": "Gemma", "avatar": true }));
    let on_sam = Ai::new(&sam, "/mcp", json!({ "only": ["/open"] }));
    let less = Ai::new(&sam, "/mcp", json!({}));
    let gemma = Ai::new(&sam, "/mcp/gemma", json!({ "user": "gemma" }));
    let gone = avatar(&sam, "Claude", "/mcp/claude");
    for user in ["gemma", "claude"] {
        let share = json!({ "ref": "/open", "user": user, "level": "write" });
        sam.ok("share", share);
    }
    let read = message("node_read", &json!({ "ref": "/open/plan.md" }));
    let write = json!({ "ref": "/open/plan.md", "text": "too late" });
    let write = message("node_write", &write);
    let all = [&on_sam, &less, &gemma, &gone];
    let slow: Vec<_> = all
        .iter()
        .flat_map(|ai| [(ai, &read), (ai, &write)])
        .map(|(ai, message)| {
            let (key, at) = (&ai.who.key, ai.at);
            let body = message.to_string();
            let host = ai.who.address.trim_start_matches("http://");
            let mut line = TcpStream::connect(host).unwrap();
            let head = format!(
                "POST {at} HTTP/1.1\r\nhost: {host}\r\nauthorization: Bearer {key}\r\n\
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
    sam.make("/", "other", "folder", json!({}));
    let only = json!({ "id": less.id, "only": ["/other"] });
    sam.ok("set_connection", only);
    sam.ok("unshare", json!({ "ref": "/open", "user": "gemma" }));
    sam.ok("turn_user", json!({ "user": "claude", "on": false }));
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
        "/users",
        "/users/dana",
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
    for op in ["me", "users", "connections"] {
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
            "to" if op.id == "remove_user" => "claude".into(),
            "to" if op.id == "read" => return None,
            "to" if other => at.into(),
            "to" => "/open".into(),
            "user" | "by" if op.id != "tally" => if other { "sam" } else { "dana" }.into(),
            "through" | "id" if other => own.into(),
            "on" if !boolean => record.into(),
            "preview" | "gone" => other.into(),
            _ if boolean => true.into(),
            "text" => "okapi".into(),
            "name" if op.id == "remove_user" => return None,
            "name" => "taken by a robot".into(),
            "handle" => "robot".into(),
            "action" => if other { "edit" } else { "send" }.into(),
            "kind" if op.id == "connect" => "ai".into(),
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
        for (was, is) in before.iter().zip(&now).filter(|(was, is)| was != is) {
            wrong.push(format!("{} changed:\n {was:?}\n {is:?}", op.id));
        }
        before = now;
    }
    // The tools that are no operation by themselves, or work in another way.
    let query = json!({ "kind": "message" });
    for at in &closed.things {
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
        let claude = avatar(sam, "Claude", "/mcp/claude");
        let share = json!({ "ref": "/open", "user": "claude", "level": "write" });
        sam.ok("share", share);
        claude
    });
}

#[test]
fn an_ai_on_an_account_gets_at_nothing_beside_its_folder() {
    stays_out(|sam| Ai::new(sam, "/mcp", json!({ "only": ["/open"] })));
}

/// This one has Admin in its folder, which an AI never gets on an account.
#[test]
fn a_script_gets_at_nothing_beside_its_folder() {
    let script = json!({ "only": ["/open"], "kind": "key", "level": "admin" });
    stays_out(|sam| Ai::new(sam, "/mcp", script));
}
