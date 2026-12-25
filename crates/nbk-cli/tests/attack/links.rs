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

/// A form with a question, an answer of Lee's and a link to it.
fn form(sam: &Person) -> (String, Person, Value) {
    let lee = person(sam, "Lee");
    let work = sam.make("/", "zebra-work", "folder", json!({}));
    let at = sam.make(&work, "signup", "form", json!({ "intro": "Hello" }));
    sam.share(&work, &lee, "read");
    let act = |who: &Person, action: &str, input: Value| {
        who.ok(
            "call",
            json!({ "ref": at, "action": action, "input": input }),
        )
    };
    act(
        sam,
        "add_question",
        json!({ "label": "Name", "type": "text", "must": true }),
    );
    act(
        sam,
        "add_question",
        json!({ "label": "Papers", "type": "files" }),
    );
    act(
        sam,
        "add_question",
        json!({ "label": "Calendar", "type": "node", "kind": "calendar" }),
    );
    act(&lee, "fill_in", json!({ "values": { "Name": "okapi" } }));
    let link = link(sam, &at);
    (at, lee, link)
}

fn call(at: &str, action: &str, input: Value) -> Value {
    json!({ "ref": at, "action": action, "input": input })
}

/// Sends a file with a link.
fn send_file(sam: &Person, link: &Value, bytes: &[u8]) -> Got {
    let key = link["key"].as_str().unwrap();
    let url = format!("{}/open/{key}/v1/upload", sam.address);
    // One that is too large is refused before it is read, and then the server may
    // have closed the connection by the time the client is done.
    let Ok(mut got) = AGENT.post(url).send(bytes) else {
        let text = "the connection was closed".into();
        return Got { status: 413, text };
    };
    let status = got.status().as_u16();
    let text = got.body_mut().read_to_string().expect("all of it");
    Got { status, text }
}

/// "Whoever fills it in from outside learns nothing: no other answers, no path, no
/// names." And can do nothing else to it.
#[test]
fn a_stranger_fills_in_a_form_and_learns_nothing() {
    let (_server, sam) = start();
    let (at, lee, link) = form(&sam);
    let words = [
        "okapi",
        "zebra",
        "Lee",
        "Sam",
        "Tidewater",
        &lee.id,
        &sam.id,
    ];
    let mut wrong = Vec::new();
    let mut ask = |op: &str, input: Value| {
        let got = stranger(&sam, &link, op, &input);
        let told: Vec<_> = words.iter().filter(|w| got.text.contains(**w)).collect();
        if !told.is_empty() {
            wrong.push(format!("{told:?} by {op} {input}: {}", got.text));
        }
        got
    };
    let shown = ask("call", call(&at, "show_form", json!({})));
    assert!(
        shown.text.contains("Name") && !shown.text.contains("Calendar"),
        "{shown:?}"
    );
    let sent = ask(
        "call",
        call(&at, "fill_in", json!({ "values": { "Name": "Rosa" } })),
    );
    assert_eq!(sent.status, 200, "{sent:?}");
    let reply = sent.json()["reply"].clone();
    let mine = json!({ "answer": reply["answer"], "key": reply["key"] });
    let got = ask("call", call(&at, "my_answer", mine.clone()));
    assert!(got.text.contains("Rosa"), "{got:?}");
    ask("get", json!({ "ref": "/" }));

    // Not the answers, not by any of the ways there are.
    let others = sam.ok("query", json!({ "ref": at, "query": { "kind": "answer" } }));
    let first = others["items"].as_array().unwrap().iter();
    let first = first
        .map(|one| one["id"].clone())
        .find(|id| *id != reply["answer"]);
    let first = first.unwrap().as_str().unwrap().to_owned();
    let record = format!("{at}#answer/{first}");
    let csv = format!("{at}/answers.csv");
    let mut tries = vec![
        ("list", json!({ "ref": at })),
        ("read", json!({ "ref": at })),
        ("read", json!({ "ref": csv })),
        ("read", json!({ "ref": at, "as": "csv" })),
        ("read", json!({ "ref": at, "as": "md" })),
        ("get", json!({ "ref": record })),
        ("read", json!({ "ref": record })),
        ("get_record", json!({ "ref": record })),
        ("query", json!({ "ref": at, "query": { "kind": "answer" } })),
        ("tally", json!({ "ref": at, "query": { "kind": "answer" } })),
        ("get_status", json!({ "ref": at })),
        ("history", json!({ "ref": at })),
        ("activity", json!({ "under": at })),
        ("describe", json!({ "ref": at })),
        ("record_changes", json!({ "ref": at, "after": 0 })),
        ("search", json!({ "text": "okapi" })),
        ("undo", json!({ "changes": [1, 2, 3, 4, 5, 6, 7, 8] })),
        (
            "merge",
            json!({ "ref": at, "base": 0, "changes": [{ "remove": { "kind": "answer", "id": first } }] }),
        ),
        (
            "call_all",
            json!({ "ref": at, "calls": [{ "action": "fill_in", "input": { "values": { "Name": "x" } } }] }),
        ),
        (
            "call",
            json!({ "ref": at, "action": "remove_answer", "on": first, "input": {} }),
        ),
    ];
    for action in ["add_question", "change_form", "tell_me"] {
        let input = json!({ "label": "x", "type": "text", "closed": true, "on": true });
        tries.push(("call", call(&at, action, input)));
    }
    for (op, input) in tries {
        let got = ask(op, input.clone());
        assert!(
            [400, 403, 404, 422].contains(&got.status),
            "{op} {input}: {got:?}"
        );
    }
    // Nor somebody else's, whatever is said about whose it is.
    for theirs in [
        json!({ "answer": first }),
        json!({ "answer": first, "key": reply["key"] }),
    ] {
        let got = ask("call", call(&at, "my_answer", theirs.clone()));
        assert_eq!(got.json()["reply"], Value::Null, "{theirs}");
        let mut change = theirs;
        change["values"] = json!({ "Name": "Eve" });
        assert_ne!(ask("call", call(&at, "fill_in", change)).status, 200);
    }
    // Something in here is neither chosen nor taken along, and nobody learns
    // whether it is there.
    for inside in [
        json!("node:top"),
        json!("/zebra-work"),
        json!("node:nothing-like-it"),
    ] {
        let got = ask(
            "call",
            call(
                &at,
                "fill_in",
                json!({ "values": { "Name": "x", "Calendar": inside } }),
            ),
        );
        assert_eq!(got.status, 400, "{got:?}");
        let got = ask(
            "call",
            call(
                &at,
                "fill_in",
                json!({ "values": { "Name": "x" }, "files": [inside] }),
            ),
        );
        assert!(
            got.status == 400 && got.text.contains("people with an account"),
            "{got:?}"
        );
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));

    // What is left is Lee's answer and Rosa's. Nobody here is said to have sent it.
    let all = sam.ok("query", json!({ "ref": at, "query": { "kind": "answer" } }));
    assert_eq!(all["items"].as_array().unwrap().len(), 2, "{all}");
    let said = sam.ok("history", json!({ "ref": at, "limit": 1 }));
    let who = &said["items"][0]["who"];
    assert_eq!(
        (&who["user"], &who["name"]),
        (&Value::Null, &json!("Somebody with a link"))
    );
    // Whoever made the form and the link hears of it all the same.
    let notices = sam.ok("notices", json!({}));
    let first = &notices["items"][0];
    assert_eq!(
        (&first["said"]["values"]["form"], &first["who"]),
        (&json!("signup"), &Value::Null),
        "{notices}"
    );
}

/// A link that is over, a form in a folder, and one that was moved or thrown out.
#[test]
fn a_form_takes_answers_only_where_its_admin_opened_it() {
    let (_server, sam) = start();
    let (at, _, link) = form(&sam);
    let fill = call(&at, "fill_in", json!({ "values": { "Name": "Rosa" } }));
    assert_eq!(stranger(&sam, &link, "call", &fill).status, 200);
    // A link to the folder was not meant for that.
    let folder = self::link(&sam, "/zebra-work");
    for action in ["show_form", "fill_in", "my_answer"] {
        let ask = call(&at, action, json!({ "values": { "Name": "Rosa" } }));
        let got = stranger(&sam, &folder, "call", &ask);
        assert_eq!(got.status, 403, "{action}: {got:?}");
    }
    assert_eq!(send_file(&sam, &folder, b"hello").status, 403);
    sam.ok("trash", json!({ "ref": at }));
    assert_ne!(stranger(&sam, &link, "call", &fill).status, 200);
    sam.ok("restore", json!({ "ref": at }));
    assert_eq!(stranger(&sam, &link, "call", &fill).status, 200);
    sam.ok("limit", json!({ "ref": "/zebra-work", "on": true }));
    assert_eq!(stranger(&sam, &link, "call", &fill).status, 404);
    sam.ok("limit", json!({ "ref": "/zebra-work", "on": false }));
    let id = link["connection"]["id"].clone();
    sam.ok("end_link", json!({ "ref": at, "id": id }));
    assert_eq!(stranger(&sam, &link, "call", &fill).status, 404);
}

/// "Outsiders will send junk: limits on size, on files and on how many per
/// address."
#[test]
fn a_stranger_can_only_send_so_much() {
    let (_server, sam) = start();
    let (at, _, link) = form(&sam);
    let sent = send_file(&sam, &link, b"<script>alert(1)</script>");
    assert_eq!(sent.status, 200, "{sent:?}");
    let blob = sent.json()["id"].clone();
    let papers = json!([{ "blob": blob, "name": "../../evil.html" }]);
    let input = json!({ "values": { "Name": "Rosa", "Papers": papers }, "files": [blob] });
    let got = stranger(&sam, &link, "call", &call(&at, "fill_in", input));
    assert_eq!(got.status, 200, "{got:?}");
    // It opens as a file that can do nothing.
    let listed = sam.ok("list", json!({ "ref": at, "limit": 1 }));
    let answer = listed["items"][0]["ref"].as_str().unwrap().to_owned();
    let inside = sam.ok("list", json!({ "ref": answer }));
    assert_eq!(inside["items"][0]["name"], "evil.html", "{inside}");
    // A blob whose hash somebody knows is not one they have sent.
    let secret = sam.ok(
        "create",
        json!({ "in": "/", "name": "s.txt", "text": "okapi" }),
    );
    let hash = secret["entry"]["hash"].clone();
    let steal = json!({ "values": { "Name": "x", "Papers": [{ "blob": hash, "name": "s" }] }, "files": [hash] });
    let got = stranger(&sam, &link, "call", &call(&at, "fill_in", steal));
    assert!(got.status == 400 && !got.text.contains("okapi"), "{got:?}");

    let large = vec![0_u8; 25 * 1024 * 1024 + 1];
    assert_eq!(send_file(&sam, &link, &large).status, 413);
    let long = json!({ "values": { "Name": "x".repeat(3000) } });
    assert_eq!(
        stranger(&sam, &link, "call", &call(&at, "fill_in", long)).status,
        400
    );
    // One that is refused does not count, and too many are.
    let mut taken = 0;
    let slowed = (0..200).any(|n| {
        let one = json!({ "values": { "Name": format!("junk {n}") } });
        let got = stranger(&sam, &link, "call", &call(&at, "fill_in", one));
        taken += usize::from(got.status == 200);
        got.status == 429
    });
    assert!(slowed && (100..=120).contains(&taken), "{taken} were taken");
    // Everybody with an account goes on as before.
    sam.ok(
        "call",
        call(&at, "fill_in", json!({ "values": { "Name": "Sam" } })),
    );
}
