//! The same as somebody who only has a link, and nothing else.

use super::phone::{basic, dav};
use super::*;

/// What a stranger asks for with a link.
fn stranger(sam: &Person, link: &Value, op: &str, input: &Value) -> Got {
    let key = link["key"].as_str().unwrap();
    let path = format!("/open/{key}/v1/{op}");
    let mut got = AGENT
        .post(format!("{}{path}", sam.address))
        .send_json(input)
        .expect("an answer");
    let status = got.status().as_u16();
    let text = got.body_mut().read_to_string().expect("all of it");
    Got { status, text }
}

fn link(who: &Person, at: &str) -> Value {
    who.ok("make_link", json!({ "ref": at }))
}

/// "A stranger learns nobody's name, not what is above, and not whose server this
/// is." "What is no file or folder, such as a calendar, shows nothing through a
/// link." Dana, who runs this folder, has a private event in it, and people talk
/// there. Somebody with the link asks for all of it.
#[test]
fn a_link_tells_nothing_of_the_people_behind_it() {
    let (_server, sam) = start();
    let (dana, lee) = (person(&sam, "Dana"), person(&sam, "Lee"));
    let work = sam.make("/", "work", "folder", json!({}));
    sam.share(&work, &dana, "admin");
    sam.share(&work, &lee, "write");
    let text = json!({ "in": work, "name": "plan.md", "text": "Open to all" });
    let plan = lee.ok("create", text)["entry"]["ref"].clone();
    let mut things = vec![work.clone(), plan.as_str().unwrap().to_owned()];
    let days = dana.make(&work, "days", "calendar", json!({}));
    let event = json!({ "title": "zebra lawyer", "start": "2026-12-28T12:00", "private": true });
    dana.ok(
        "call",
        json!({ "ref": days, "action": "add", "input": event }),
    );
    let talk = dana.make(&work, "talk", "channel", json!({}));
    let send = json!({ "text": "zebra! Kim is ill" });
    lee.ok(
        "call",
        json!({ "ref": talk, "action": "send", "input": send }),
    );
    let first = |at: &str, kind: &str| {
        let all = dana.ok("query", json!({ "ref": at, "query": { "kind": kind } }));
        let id = all["items"][0]["id"].as_str().unwrap().to_owned();
        format!("{at}#{kind}/{id}")
    };
    things.extend([first(&days, "event"), first(&talk, "message"), days, talk]);
    let table = dana.make(&work, "table", "table", json!({}));
    let code = dana.make(&work, "code", "repository", json!({}));
    things.extend([format!("{code}/main"), table, code]);
    things.extend(["/", "/plan.md", "/days", "/talk", "/table", "/code"].map(str::to_owned));

    let words = [
        "zebra",
        "Dana",
        "Lee",
        "Sam",
        "Tidewater",
        "dana",
        "lee",
        &dana.id,
        &lee.id,
        &sam.id,
    ];
    let mut wrong = Vec::new();
    let mut opened = 0;
    let nodes: Vec<&String> = things
        .iter()
        .filter(|at| !at.contains(['/', '#']))
        .collect();
    for to in nodes {
        let link = link(&dana, to);
        for at in &things {
            for (op, input) in [
                ("get", json!({ "ref": at })),
                ("list", json!({ "ref": at })),
                ("read", json!({ "ref": at })),
                ("read", json!({ "ref": at, "as": "ics" })),
                ("read", json!({ "ref": at, "as": "text" })),
                ("read", json!({ "ref": at, "from": 0, "to": 5000 })),
            ] {
                let got = stranger(&sam, &link, op, &input);
                opened += usize::from(got.status == 200);
                let found: Vec<_> = words.iter().filter(|w| got.text.contains(**w)).collect();
                if !found.is_empty() {
                    let text: String = got.text.chars().take(400).collect();
                    wrong.push(format!("{found:?} by {op} {input}: {text}"));
                }
                let key = link["key"].as_str().unwrap();
                let get = format!(
                    "{}/open/{key}/v1/{op}?ref={}",
                    sam.address,
                    at.replace('#', "%23")
                );
                let got = AGENT
                    .get(get)
                    .call()
                    .expect("an answer")
                    .body_mut()
                    .read_to_string();
                let got = got.unwrap_or_default();
                let found: Vec<_> = words.iter().filter(|w| got.contains(**w)).collect();
                if !found.is_empty() {
                    let text: String = got.chars().take(400).collect();
                    wrong.push(format!("{found:?} by GET {op} {at}: {text}"));
                }
            }
        }
    }
    assert!(opened > 10, "only {opened} worked");
    wrong.sort();
    wrong.dedup();
    let many = wrong.len();
    wrong.truncate(25);
    assert!(wrong.is_empty(), "{many}:\n{}", wrong.join("\n"));
}

/// "An AI cannot make one." Not on an account, and not as an avatar that is an
/// Admin of the folder either.
#[test]
fn no_ai_opens_something_to_everybody() {
    let (_server, sam) = start();
    let work = sam.make("/", "work", "folder", json!({}));
    let text = json!({ "in": work, "name": "plan.md", "text": "Not for all" });
    sam.ok("create", text);
    sam.ok("add_user", json!({ "name": "Claude", "avatar": true }));
    let share = json!({ "ref": work, "user": "claude", "level": "admin" });
    sam.ok("share", share);
    let mut wrong = Vec::new();
    for (name, level) in [("write", "write"), ("admin", "admin")] {
        let new = json!({ "user": "claude", "name": "Claude", "kind": "ai", "level": level });
        let made = sam.run("connect", new);
        if made.status != 200 {
            continue;
        }
        let claude = Person {
            key: made.json()["key"].as_str().unwrap().to_owned(),
            ..sam.clone()
        };
        let got = claude.run("make_link", json!({ "ref": work }));
        if got.status == 200 {
            wrong.push(format!("an avatar with {name}: {got:?}"));
        }
    }
    let ai = sam.connect("ai", "admin");
    let got = ai.run("make_link", json!({ "ref": work }));
    if got.status == 200 {
        wrong.push(format!("an AI of Sam's: {got:?}"));
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// "The server takes such a key at `/open/link_…` and at no other address, because
/// only there it asks for the password." Calendar apps and Git send a name and a
/// key.
#[test]
fn no_other_door_takes_the_key_of_a_link() {
    let (_server, sam) = start();
    let work = sam.make("/", "work", "folder", json!({}));
    sam.make(&work, "days", "calendar", json!({}));
    let code = sam.make(&work, "code", "repository", json!({}));
    let mut wrong = Vec::new();
    for at in [&work, &code] {
        let made = link(&sam, at);
        let anybody = Person {
            key: made["key"].as_str().unwrap().to_owned(),
            ..sam.clone()
        };
        for (method, path) in [
            ("PROPFIND", "/dav/".to_owned()),
            ("PROPFIND", "/dav/calendars/".to_owned()),
            ("GET", "/dav/".to_owned()),
            (
                "GET",
                format!("/git/{code}.git/info/refs?service=git-upload-pack"),
            ),
            (
                "GET",
                "/git/work/code.git/info/refs?service=git-upload-pack".to_owned(),
            ),
            (
                "GET",
                "/git/code.git/info/refs?service=git-upload-pack".to_owned(),
            ),
        ] {
            let got = dav(&anybody, method, &path, "");
            if ![401, 403, 404].contains(&got.status) {
                wrong.push(format!("{method} {path}: {got:?}"));
            }
        }
        for path in [
            "/mcp",
            "/v1/me",
            "/v1/list?ref=/",
            "/v1/live",
            "/v1/text?ref=/plan.md",
        ] {
            let got = anybody.get(path, &[]);
            let named = anybody.get(path, &[("x-nbk-key", &basic(&sam.id, &anybody.key))]);
            if got.status == 200 || named.status == 200 {
                wrong.push(format!("{path}: {got:?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// "It shows no more than somebody would see who was given Read there." In the
/// folder is a shortcut to something else, which whoever made the link can open.
/// And later somebody closes a part of it, moves it away or throws it out.
#[test]
fn a_link_shows_no_more_than_its_folder() {
    let (_server, sam) = start();
    let work = sam.make("/", "work", "folder", json!({}));
    let legal = sam.make("/", "legal", "folder", json!({}));
    let file = |at: &str, name: &str| {
        let new = json!({ "in": at, "name": name, "text": format!("okapi in {name}") });
        sam.ok("create", new)["entry"]["ref"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let secret = file(&legal, "zebra.md");
    sam.ok(
        "link",
        json!({ "to": secret, "in": work, "name": "short.md" }),
    );
    sam.ok("link", json!({ "to": legal, "in": work, "name": "room" }));
    let made = link(&sam, &work);
    let mut wrong = Vec::new();
    let mut nothing = |when: &str, at: &str| {
        for op in ["get", "list", "read"] {
            let got = stranger(&sam, &made, op, &json!({ "ref": at }));
            // What they asked for may be in the answer.
            let said = got.text.replace(at, "");
            if said.contains("zebra") || said.contains("okapi") {
                wrong.push(format!("{when}, {op} {at}: {got:?}"));
            }
        }
    };
    for at in ["/", "/short.md", "/room", "/room/zebra.md", &secret, &legal] {
        nothing("a shortcut", at);
    }
    let deep = sam.make(&work, "deep", "folder", json!({}));
    let one = file(&deep, "zebra.md");
    let seen = stranger(&sam, &made, "read", &json!({ "ref": one }));
    assert!(seen.text.contains("okapi"), "{seen:?}");
    sam.ok("limit", json!({ "ref": deep, "on": true }));
    for at in ["/", "/deep", "/deep/zebra.md", &deep, &one] {
        nothing("limited", at);
    }
    // A size would tell how much is in there.
    let all = stranger(&sam, &made, "get", &json!({ "ref": "/" }));
    assert_eq!((all.status, &all.json()["total"]), (200, &Value::Null));
    sam.ok("limit", json!({ "ref": deep, "on": false }));
    sam.ok("move", json!({ "ref": deep, "to": legal }));
    for at in ["/", "/deep/zebra.md", &deep, &one] {
        nothing("moved away", at);
    }
    sam.ok("move", json!({ "ref": deep, "to": work }));
    sam.ok("trash", json!({ "ref": deep }));
    for at in ["/", "/deep/zebra.md", &deep, &one] {
        nothing("in the trash", at);
    }
    sam.ok("trash", json!({ "ref": work }));
    for at in ["/", &work] {
        nothing("all of it in the trash", at);
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Sam runs everything and may act as Eve. Somebody with a link of Sam's may not.
#[test]
fn nobody_acts_as_somebody_with_a_link() {
    let (_server, sam) = start();
    let eve = person(&sam, "Eve");
    let diary = json!({ "in": eve.home(), "name": "diary.txt", "text": "Dear okapi" });
    let diary = eve.ok("create", diary)["entry"]["ref"].clone();
    let made = link(&sam, "/");
    let key = made["key"].as_str().unwrap();
    for at in [
        "/",
        "/diary.txt",
        "/users/eve/diary.txt",
        diary.as_str().unwrap(),
    ] {
        for op in ["get", "list", "read"] {
            let got = stranger(&sam, &made, op, &json!({ "ref": at, "act_as": "eve" }));
            assert_ne!(got.status, 200, "{op} {at}: {got:?}");
            let get = format!("/open/{key}/v1/{op}?ref={at}&act_as=eve");
            let got = AGENT.get(format!("{}{get}", sam.address)).call().unwrap();
            assert_ne!(got.status().as_u16(), 200, "GET {op} {at}");
            // And not without it either, although the link is to everything.
            let got = stranger(&sam, &made, op, &json!({ "ref": at }));
            let said = got.text.replace(at, "");
            assert!(
                !said.contains("okapi") && !said.contains("diary"),
                "{got:?}"
            );
        }
    }
}

/// Whoever uses a link is not whoever made it. Nothing on that account changes.
#[test]
fn a_stranger_leaves_no_trace_on_the_account_behind_a_link() {
    let (_server, sam) = start();
    let work = sam.make("/", "work", "folder", json!({}));
    let text = json!({ "in": work, "name": "plan.md", "text": "Open to all" });
    sam.ok("create", text);
    let made = link(&sam, &work);
    let state = || {
        let mut me = sam.ok("me", json!({}));
        super::mcp::steady(&mut me);
        (me, sam.ok("suggest", json!({ "text": "" })))
    };
    let before = state();
    let key = made["key"].as_str().unwrap();
    for op in ["get", "list", "read"] {
        for at in ["/", "/plan.md"] {
            let path = format!("{}/open/{key}/v1/{op}", sam.address);
            let ask = AGENT.post(path).header("nbk-zone", "Asia/Tokyo");
            let got = ask.send_json(json!({ "ref": at, "request": "mine" }));
            assert!(got.is_ok());
        }
    }
    assert_eq!(state(), before);
}
