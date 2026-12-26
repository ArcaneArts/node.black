//! What a vault gives out, to whom, and what it never says. Most of these are
//! attacks.

use nbk_driver::*;
use nbk_driver_test::{Rig, Sample, problems};
use nbk_vault::Vaults;
use std::sync::Arc;

const KEY: &str = "age1ql3z7hjy54pw3hyww5ayyfg7zqgvc7w3j2elw8zmrj2kg5sfn9aqmcac8p";
const OTHER: &str = "age1lggyhqrw2nlhcxprm67z43rta597azn8gknawjehu9d9dl0jq3yqqvfafg";

async fn vault(input: Value) -> Rig {
    Rig::create(Arc::new(Vaults), "vault", input).await.unwrap()
}

fn login() -> Value {
    json!({
        "title": "Harbor", "user": "sam@example.org", "password": "hunter2",
        "addresses": ["https://harbor.example.org"], "totp": "JBSWY3DPEHPK3PXP",
        "notes": "mind the gap",
        "fields": [{ "name": "PIN", "value": "9041", "hidden": true }],
    })
}
fn variable(name: &str, value: &str) -> Value {
    json!({ "sort": "variable", "title": name, "value": value })
}

async fn add(rig: &Rig, entry: Value) -> String {
    let reply = rig.act(Level::Write, "add", None, entry).await.unwrap();
    reply["ids"][0].as_str().unwrap().to_owned()
}
async fn open(rig: &Rig) -> Value {
    rig.act(Level::Read, "open", None, json!({})).await.unwrap()
}
async fn reveal(rig: &Rig, id: &str, field: &str) -> Result<Value> {
    let ask = json!({ "field": field, "why": "copied" });
    let reply = rig.act(Level::Read, "reveal", Some(id), ask).await?;
    Ok(reply["value"].clone())
}

#[tokio::test]
async fn passes_what_every_driver_has_to() {
    let entry =
        json!({ "id": "0123456789abcdef", "show": "v1.1.a", "hide": "v1.1.b", "seen": null });
    let again = json!({ "id": "fedcba9876543210", "show": "v1.1.a", "hide": "v1.1.b" });
    let ordinary = Sample {
        kind: "vault",
        create: json!({ "ask": false, "within": 120 }),
        steps: vec![
            ("set", json!({ "name": "PORT", "value": "1" })),
            ("add", login()),
            (
                "add_all",
                json!({ "entries": [login(), variable("A", "b")] }),
            ),
            ("open", json!({})),
            ("reveal", json!({ "field": "all" })),
            ("change", json!({ "title": "Quay" })),
            ("past", json!({})),
            ("export", json!({ "as": "env" })),
            ("rules", json!({ "within": 3600 })),
            ("remove", json!({})),
        ],
    };
    let sealed = Sample {
        kind: "vault",
        create: json!({ "sealed": true, "key": KEY, "box": "b", "people": "p" }),
        steps: vec![
            ("knock", json!({ "key": KEY })),
            ("write", json!({ "gen": 1, "entries": [entry, again] })),
            ("open", json!({})),
            (
                "let_in",
                json!({ "user": "sam", "key": KEY, "box": "c", "people": "q", "seen": "p", "gen": 1 }),
            ),
            (
                "keep_file",
                json!({ "key": OTHER, "box": "f", "people": "q", "seen": "q", "gen": 1 }),
            ),
            (
                "turn",
                json!({ "gen": 1, "seen": "q", "boxes": { "sam": "d" }, "link": "l", "people": "r", "file_box": "g" }),
            ),
        ],
    };
    let found = problems(Arc::new(Vaults), vec![ordinary, sealed]).await;
    assert_eq!(found, [""; 0]);
}

/// Every action, with something it would take.
fn everything(id: &str) -> Vec<(&'static str, Option<String>, Value)> {
    let on = Some(id.to_owned());
    vec![
        ("open", None, json!({})),
        ("reveal", on.clone(), json!({ "field": "password" })),
        ("past", on.clone(), json!({})),
        ("export", None, json!({})),
        ("export", None, json!({ "as": "env" })),
        ("add", None, login()),
        ("add", None, variable("A", "b")),
        ("add_all", None, json!({ "entries": [login()] })),
        ("change", on.clone(), json!({ "title": "x" })),
        ("set", None, json!({ "name": "A", "value": "b" })),
        ("remove", on, json!({})),
        ("rules", None, json!({ "within": 3600 })),
        ("knock", None, json!({ "key": KEY })),
        ("write", None, json!({ "gen": 1, "entries": [] })),
        (
            "let_in",
            None,
            json!({ "user": "sam", "key": KEY, "box": "c", "people": "q", "seen": "p", "gen": 1 }),
        ),
        (
            "turn",
            None,
            json!({ "gen": 1, "boxes": {}, "link": "l", "people": "r", "seen": "p" }),
        ),
        (
            "keep_file",
            None,
            json!({ "key": KEY, "box": "f", "people": "q", "seen": "p", "gen": 1 }),
        ),
    ]
}

#[tokio::test]
async fn nothing_happens_without_proof_and_it_runs_out() {
    let rig = vault(json!({})).await;
    rig.proves("sam");
    let id = add(&rig, login()).await;
    assert_eq!(reveal(&rig, &id, "password").await, Ok(json!("hunter2")));
    // The clock runs from the proof, and using it does not wind it up.
    rig.wait(59_000);
    assert_eq!(open(&rig).await["left"], 1000);
    assert!(reveal(&rig, &id, "password").await.is_ok());
    rig.wait(2_000);
    let tried: Vec<_> = everything(&id)
        .into_iter()
        .map(|(action, ..)| action)
        .collect();
    for action in Vaults.manifest().kinds[0].actions.iter().map(|def| &def.id) {
        assert!(tried.contains(&action.as_str()), "{action} is not tried");
    }
    for (action, on, input) in everything(&id) {
        let answer = rig.act(Level::Admin, action, on.as_deref(), input).await;
        assert_eq!(answer, Err(Error::Prove), "{action}");
    }
    // Somebody else's proof is theirs, and an AI, a key and a runner have none.
    rig.proves("dana");
    let me = rig.cx("sam", Level::Admin).caller;
    assert!(
        rig.act_as("dana", Level::Read, "open", None, json!({}))
            .await
            .is_ok()
    );
    let now = Some(rig.now());
    for caller in [
        me.clone(),
        Caller {
            proved: now,
            ai: true,
            ..me.clone()
        },
        Caller {
            proved: None,
            through: Some("a script".into()),
            ..me
        },
        Caller {
            level: Level::Admin,
            ..Caller::nobody()
        },
    ] {
        let call = Call {
            action: "open".into(),
            ..Call::default()
        };
        assert_eq!(
            Vaults.act(&rig.cx_for(caller), &call).await,
            Err(Error::Prove)
        );
    }
}

#[tokio::test]
async fn how_long_it_lasts_has_an_end() {
    for within in [
        json!(59),
        json!(3601),
        json!(0),
        json!(-60),
        json!(1e12),
        json!(60.5),
    ] {
        let made = Rig::create(Arc::new(Vaults), "vault", json!({ "within": within })).await;
        assert!(made.is_err(), "{within}");
    }
    let rig = vault(json!({ "within": 3600 })).await;
    rig.proves("sam");
    rig.wait(3_600_000);
    assert_eq!(open(&rig).await["left"], 0);
    rig.wait(1);
    let late = rig.act(Level::Read, "open", None, json!({})).await;
    assert_eq!(late, Err(Error::Prove));
    // Making it longer is for an Admin who is there.
    rig.proves("sam");
    let more = json!({ "within": 60 });
    let answer = rig.act(Level::Write, "rules", None, more.clone()).await;
    assert_eq!(
        answer,
        Err(Error::NoAccess {
            needs: Level::Admin
        })
    );
    rig.act(Level::Admin, "rules", None, more).await.unwrap();
    rig.wait(60_001);
    let late = rig.act(Level::Read, "open", None, json!({})).await;
    assert_eq!(late, Err(Error::Prove));
}

#[tokio::test]
async fn one_with_only_variables_can_go_without() {
    let rig = vault(json!({ "ask": false })).await;
    let port = add(&rig, variable("PORT", "4747")).await;
    assert_eq!(reveal(&rig, &port, "value").await, Ok(json!("4747")));
    // The first of another sort needs proof before it is saved.
    for (action, input) in [
        ("add", login()),
        ("add", json!({ "title": "x", "sort": "note", "notes": "y" })),
        (
            "add",
            json!({ "title": "x", "sort": "passkey", "passkey": { "key": "y" } }),
        ),
        (
            "add_all",
            json!({ "entries": [variable("A", "b"), login()] }),
        ),
    ] {
        let answer = rig.act(Level::Write, action, None, input).await;
        assert_eq!(answer, Err(Error::Prove), "{action}");
    }
    assert_eq!(open(&rig).await["entries"].as_array().unwrap().len(), 1);
    // A variable does not become something else, and hides nothing else.
    for change in [
        json!({ "password": "x" }),
        json!({ "totp": "JBSWY3DPEHPK3PXP" }),
        json!({ "fields": [{ "name": "a", "value": "b", "hidden": true }] }),
        json!({ "sort": "login" }),
    ] {
        let answer = rig.act(Level::Write, "change", Some(&port), change).await;
        assert!(matches!(answer, Err(Error::BadInput { .. })), "{answer:?}");
    }

    rig.proves("sam");
    let login = add(&rig, login()).await;
    rig.wait(60_001);
    let locked = async || rig.act(Level::Read, "open", None, json!({})).await == Err(Error::Prove);
    assert!(locked().await);
    // Nothing makes it stop: not taking the entry out, and not being asked to.
    rig.proves("sam");
    rig.act(Level::Write, "remove", Some(&login), json!({}))
        .await
        .unwrap();
    let stop = rig
        .act(Level::Admin, "rules", None, json!({ "ask": false }))
        .await;
    assert!(matches!(stop, Err(Error::BadInput { .. })), "{stop:?}");
    rig.wait(60_001);
    assert!(locked().await);
}

#[tokio::test]
async fn read_reads_and_only_write_changes() {
    let rig = vault(json!({})).await;
    rig.proves("sam");
    let id = add(&rig, login()).await;
    for (action, on, input) in everything(&id) {
        let answer = rig.act(Level::Read, action, on.as_deref(), input).await;
        let needs = Vaults.manifest().kinds[0].action(action).unwrap().needs;
        let refused = matches!(answer, Err(Error::NoAccess { .. }));
        assert_eq!(refused, needs > Level::Read, "{action}: {answer:?}");
    }
}

#[tokio::test]
async fn everything_that_leaves_is_in_the_log_and_nothing_hidden_is() {
    let rig = vault(json!({})).await;
    rig.proves("sam");
    let id = add(&rig, login()).await;
    let port = add(&rig, variable("PORT", "4747")).await;
    let seen = open(&rig).await;
    for field in ["password", "code", "totp", "notes", "fields/0"] {
        reveal(&rig, &id, field).await.unwrap();
    }
    let ask = json!({ "field": "all" });
    let all = rig
        .act(Level::Read, "reveal", Some(&id), ask)
        .await
        .unwrap();
    assert_eq!(all["entry"]["password"], "hunter2");
    rig.act(
        Level::Read,
        "export",
        None,
        json!({ "entries": [port], "as": "env" }),
    )
    .await
    .unwrap();
    rig.act(Level::Read, "export", None, json!({}))
        .await
        .unwrap();
    rig.act(
        Level::Write,
        "change",
        Some(&id),
        json!({ "password": "hunter3" }),
    )
    .await
    .unwrap();
    rig.act(Level::Read, "past", Some(&id), json!({}))
        .await
        .unwrap();

    let copied = format!("sam copied something from it #entry/{id}");
    let mut expected = vec!["sam opened it".to_owned()];
    expected.extend(std::iter::repeat_n(copied, 5));
    expected.extend([
        format!("sam looked at something hidden in it #entry/{id}"),
        format!("sam exported from it #entry/{port}"),
        "sam exported from it".into(),
        format!("sam looked at earlier versions #entry/{id}"),
    ]);
    assert_eq!(rig.was_shown(), expected);

    // Opening it shows what there is, and none of what is hidden.
    let seen = seen.to_string();
    let said = [rig.activity().join("\n"), rig.was_shown().join("\n")].join("\n");
    for hidden in ["hunter", "JBSWY3DPEHPK3PXP", "mind the gap", "9041", "4747"] {
        assert!(!seen.contains(hidden), "opening it shows {hidden}");
        assert!(!said.contains(hidden), "somebody is told {hidden}");
    }
    for name in ["Harbor", "PORT", "sam@example.org"] {
        assert!(seen.contains(name), "{name}");
        assert!(!said.contains(name), "somebody is told {name}");
    }
}

#[tokio::test]
async fn records_say_nothing_in_the_open() {
    let rig = vault(json!({})).await;
    rig.proves("sam");
    let id = add(&rig, login()).await;
    rig.act(
        Level::Write,
        "change",
        Some(&id),
        json!({ "title": "Quay" }),
    )
    .await
    .unwrap();
    for def in &Vaults.manifest().kinds[0].records {
        assert!(def.closed, "{} is open", def.id);
        for record in rig.records(&def.id) {
            for (name, value) in &record.fields {
                let known = match name.as_str() {
                    // Sealed. What is inside is only there after opening it.
                    "show" | "hide" => value.as_str().unwrap().starts_with("sealed:"),
                    "asks" | "sealed" => value.is_boolean(),
                    "within" | "changed" | "made" | "gen" => value.is_number(),
                    "by" | "user" => value == "sam",
                    "entry" => *value == id.as_str(),
                    "stamp" => value.is_string(),
                    _ => false,
                };
                assert!(known, "{}.{name} says {value}", record.kind);
            }
            // One part does not open as another, nor in another entry.
            for (entry, part) in [(id.as_str(), "hide"), ("other", "show")] {
                if def.id == "entry" {
                    let cx = rig.cx("sam", Level::Read);
                    let sealed = record.text("show");
                    assert!(
                        cx.unseal(&format!("entry/{entry}/{part}"), sealed)
                            .await
                            .is_err()
                    );
                }
            }
        }
    }
    // Neither the numbers nor the search know anything.
    let cx = rig.cx("sam", Level::Read);
    assert_eq!(Vaults.stats(&cx).await, Ok(vec![]));
    for record in rig.records("entry") {
        assert_eq!(Vaults.scrape(&cx, &Item::Record(record)).await, Ok(vec![]));
    }
}

#[tokio::test]
async fn nobody_writes_over_what_they_have_not_seen() {
    let rig = vault(json!({})).await;
    rig.proves("sam");
    let id = add(&rig, login()).await;
    let stamp = open(&rig).await["entries"][0]["stamp"].clone();
    let change = |title: &str| json!({ "title": title, "seen": stamp });
    rig.act(Level::Write, "change", Some(&id), change("Quay"))
        .await
        .unwrap();
    let late = rig
        .act(Level::Write, "change", Some(&id), change("Pier"))
        .await;
    assert!(matches!(late, Err(Error::Conflict { .. })), "{late:?}");
    // Nor does saving the same thing again make a version of it.
    rig.act(
        Level::Write,
        "change",
        Some(&id),
        json!({ "title": "Quay" }),
    )
    .await
    .unwrap();
    let past = rig
        .act(Level::Read, "past", Some(&id), json!({}))
        .await
        .unwrap();
    assert_eq!(past["versions"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn an_old_password_can_be_read_and_only_of_its_entry() {
    let rig = vault(json!({})).await;
    rig.proves("sam");
    let id = add(&rig, login()).await;
    let other = add(&rig, json!({ "title": "Other" })).await;
    for i in 0..60 {
        rig.wait(10);
        let change = json!({ "password": format!("p{i}") });
        rig.act(Level::Write, "change", Some(&id), change)
            .await
            .unwrap();
    }
    let past = rig
        .act(Level::Read, "past", Some(&id), json!({}))
        .await
        .unwrap();
    let versions = past["versions"].as_array().unwrap();
    assert_eq!(versions.len(), 50, "the oldest are forgotten");
    let latest = versions[0]["id"].as_str().unwrap();
    let ask = json!({ "field": "password", "past": latest });
    let old = rig
        .act(Level::Read, "reveal", Some(&id), ask.clone())
        .await
        .unwrap();
    assert_eq!(old["value"], "p58");
    let wrong = rig.act(Level::Read, "reveal", Some(&other), ask).await;
    assert!(matches!(wrong, Err(Error::NotFound { .. })), "{wrong:?}");
    // With the entry, all of them go.
    rig.act(Level::Write, "remove", Some(&id), json!({}))
        .await
        .unwrap();
    assert_eq!(rig.records("past"), []);
}

#[tokio::test]
async fn variables_become_a_file() {
    let rig = vault(json!({ "ask": false })).await;
    let set = async |name: &str, value: &str| {
        let input = json!({ "name": name, "value": value });
        rig.act(Level::Write, "set", None, input).await.unwrap()["ids"][0].clone()
    };
    set("PORT", "1").await;
    let b = set("B", "two words").await;
    set("PORT", "4747").await;
    let env = async |ask: Value| {
        let got = rig.act(Level::Read, "export", None, ask).await;
        got.map(|got| got["text"].as_str().unwrap().to_owned())
    };
    assert_eq!(
        env(json!({ "as": "env" })).await.unwrap(),
        "B='two words'\nPORT=4747\n"
    );
    let one = json!({ "as": "env", "entries": [b] });
    assert_eq!(env(one).await.unwrap(), "B='two words'\n");
    let gone = json!({ "as": "env", "entries": ["nobody"] });
    assert!(matches!(env(gone).await, Err(Error::NotFound { .. })));
}

#[tokio::test]
async fn a_code_comes_without_its_secret() {
    let rig = vault(json!({})).await;
    rig.proves("sam");
    let id = add(&rig, login()).await;
    let ask = json!({ "field": "code" });
    let code = rig
        .act(Level::Read, "reveal", Some(&id), ask)
        .await
        .unwrap();
    assert_eq!(code["value"].as_str().unwrap().len(), 6);
    assert!(
        (1..=30_000).contains(&code["left"].as_i64().unwrap()),
        "{code}"
    );
    assert!(!code.to_string().contains("JBSW"), "{code}");
}

async fn sealed() -> Rig {
    let rig =
        vault(json!({ "sealed": true, "key": KEY, "box": "box of sam", "people": "p1" })).await;
    for user in ["sam", "dana", "lee"] {
        rig.give(user, Some(Level::Write));
        rig.proves(user);
    }
    rig
}
const ID: &str = "0123456789abcdef";
fn entry(seen: Value, text: &str) -> Value {
    json!([{ "id": ID, "show": format!("{text} seen"), "hide": format!("{text} hidden"), "seen": seen }])
}

#[tokio::test]
async fn an_encrypted_one_takes_and_gives_only_what_is_encrypted() {
    // Without keys there is nothing to encrypt with, and it always asks.
    for input in [
        json!({ "sealed": true }),
        json!({ "sealed": true, "ask": false, "key": KEY, "box": "b", "people": "p" }),
        json!({ "sealed": true, "key": "AGE-SECRET-KEY-1QQQ", "box": "b", "people": "p" }),
    ] {
        assert!(
            Rig::create(Arc::new(Vaults), "vault", input.clone())
                .await
                .is_err(),
            "{input}"
        );
    }
    let rig = sealed().await;
    for (action, input) in [
        ("add", login()),
        ("add", variable("PORT", "1")),
        ("add_all", json!({ "entries": [login()] })),
        ("set", json!({ "name": "PORT", "value": "1" })),
        ("export", json!({ "as": "env" })),
    ] {
        let answer = rig.act(Level::Write, action, None, input).await;
        assert!(
            matches!(answer, Err(Error::Unsupported { .. })),
            "{action}: {answer:?}"
        );
    }
    let write = json!({ "gen": 1, "entries": entry(Value::Null, "v1") });
    rig.act(Level::Write, "write", None, write.clone())
        .await
        .unwrap();
    // It is there already.
    let again = rig.act(Level::Write, "write", None, write).await;
    assert!(matches!(again, Err(Error::Conflict { .. })), "{again:?}");
    let stamp = open(&rig).await["entries"][0]["stamp"].clone();
    let next = json!({ "gen": 1, "entries": entry(stamp, "v2") });
    rig.act(Level::Write, "write", None, next).await.unwrap();
    let ask = json!({ "field": "password" });
    let got = rig.act(Level::Read, "reveal", Some(ID), ask).await.unwrap();
    assert_eq!(got, json!({ "hide": "v2 hidden", "gen": 1 }));
    // An ordinary one has no use for keys.
    let rig = vault(json!({})).await;
    rig.proves("sam");
    for (action, input) in [
        (
            "write",
            json!({ "gen": 1, "entries": entry(Value::Null, "v1") }),
        ),
        ("knock", json!({ "key": KEY })),
        (
            "keep_file",
            json!({ "gen": 1, "key": KEY, "box": "b", "people": "p", "seen": "p" }),
        ),
    ] {
        let answer = rig.act(Level::Write, action, None, input).await;
        assert!(
            matches!(answer, Err(Error::Unsupported { .. })),
            "{action}: {answer:?}"
        );
    }
}

#[tokio::test]
async fn somebody_is_let_in_with_the_key_they_left() {
    let rig = sealed().await;
    // Dana only reads, and can leave a key all the same.
    let knock = async |key: &str| {
        rig.act_as("dana", Level::Read, "knock", None, json!({ "key": key }))
            .await
    };
    knock(OTHER).await.unwrap();
    knock(OTHER).await.unwrap();
    assert_eq!(rig.told("sam"), ["dana waits to be let into My vault"]);
    let keys = async |user: &str| {
        rig.act_as(user, Level::Read, "open", None, json!({}))
            .await
            .unwrap()["keys"]
            .clone()
    };
    assert_eq!(
        keys("dana").await["me"],
        json!({ "key": OTHER, "box": null, "gen": null })
    );
    let let_in = |key: &str, generation: i64| json!({ "user": "dana", "key": key, "box": "box of dana", "people": "p2", "seen": "p1", "gen": generation });
    // With another key than the one that is there, somebody swapped it meanwhile.
    for wrong in [let_in(KEY, 1), let_in(OTHER, 2)] {
        let answer = rig.act(Level::Write, "let_in", None, wrong).await;
        assert!(matches!(answer, Err(Error::Conflict { .. })), "{answer:?}");
    }
    rig.act(Level::Write, "let_in", None, let_in(OTHER, 1))
        .await
        .unwrap();
    assert_eq!(keys("dana").await["me"]["box"], "box of dana");
    // Nobody gets the box of somebody else, or can put one there with Read.
    let of_lee = keys("lee").await.to_string();
    assert!(!of_lee.contains("box of"), "{of_lee}");
    let answer = rig
        .act_as("lee", Level::Read, "let_in", None, let_in(OTHER, 1))
        .await;
    assert_eq!(
        answer,
        Err(Error::NoAccess {
            needs: Level::Write
        })
    );
    // A new key has to be let in again.
    knock(KEY).await.unwrap();
    assert_eq!(keys("dana").await["me"]["box"], Value::Null);
}

#[tokio::test]
async fn whoever_opens_it_with_its_file_asks_nobody() {
    let rig = sealed().await;
    let opened = json!({ "key": OTHER, "gen": 1, "box": "box of dana" });
    rig.act_as("dana", Level::Read, "knock", None, opened)
        .await
        .unwrap();
    assert!(rig.told("sam").is_empty());
    let said = rig.activity().join("\n");
    assert!(said.contains("opened it with its file"), "{said}");
    assert!(!said.contains("asked to be let in"), "{said}");
}

#[tokio::test]
async fn after_the_key_was_changed_nothing_is_saved_with_the_old_one() {
    let rig = sealed().await;
    for user in ["dana", "lee"] {
        rig.act_as(user, Level::Read, "knock", None, json!({ "key": OTHER }))
            .await
            .unwrap();
        let seen = rig.records("about")[0].text("people").to_owned();
        let input = json!({ "user": user, "key": OTHER, "box": "b1", "people": "p", "seen": seen, "gen": 1 });
        rig.act(Level::Write, "let_in", None, input).await.unwrap();
    }
    let turn = |boxes: Value| json!({ "gen": 1, "seen": "p", "boxes": boxes, "link": "l2", "people": "p2" });
    // Nobody locks themselves out, or gives a key to somebody who left none.
    for wrong in [
        json!({ "dana": "b2" }),
        json!({ "sam": "s2", "nobody": "n2" }),
        json!({ "sam": "" }),
    ] {
        assert!(
            rig.act(Level::Write, "turn", None, turn(wrong.clone()))
                .await
                .is_err(),
            "{wrong}"
        );
    }
    let new = turn(json!({ "sam": "s2", "dana": "d2" }));
    rig.act(Level::Write, "turn", None, new.clone())
        .await
        .unwrap();
    // Lee is out, and Lee's app cannot save with what it has.
    let keys = rig
        .act_as("lee", Level::Read, "open", None, json!({}))
        .await
        .unwrap()["keys"]
        .clone();
    assert_eq!((&keys["me"], &keys["gen"]), (&Value::Null, &json!(2)));
    let old = json!({ "gen": 1, "entries": entry(Value::Null, "v1") });
    for (action, input) in [("write", old), ("turn", new)] {
        let answer = rig.act(Level::Write, action, None, input).await;
        assert!(matches!(answer, Err(Error::Conflict { .. })), "{answer:?}");
    }
    let next = json!({ "gen": 2, "entries": entry(Value::Null, "v2") });
    rig.act(Level::Write, "write", None, next).await.unwrap();
    // Taking the change of the key back would leave what was saved with it behind
    // a key that is in no box any more.
    let link = rig.records("link").pop().unwrap();
    let gone = Edit {
        before: Some(link),
        after: None,
    };
    let nobody = rig.cx_for(Caller::nobody());
    assert!(Vaults.check(&nobody, &[gone]).await.is_err());
}

#[tokio::test]
async fn two_lists_of_who_has_a_key_do_not_write_over_each_other() {
    let rig = sealed().await;
    for user in ["dana", "lee"] {
        rig.act_as(user, Level::Read, "knock", None, json!({ "key": OTHER }))
            .await
            .unwrap();
    }
    let people = |list: &str, seen: &str| json!({ "gen": 1, "key": OTHER, "box": "b", "people": list, "seen": seen, "user": "dana" });
    rig.act(Level::Write, "let_in", None, people("with dana", "p1"))
        .await
        .unwrap();
    // Whoever looked before that does not know that Dana is in it.
    let mut lee = people("with lee", "p1");
    lee["user"] = json!("lee");
    let mut file = people("with a file", "p1");
    file.as_object_mut().unwrap().remove("user");
    let turn =
        json!({ "gen": 1, "boxes": { "sam": "s" }, "link": "l", "people": "x", "seen": "p1" });
    for (action, input) in [("let_in", lee), ("keep_file", file), ("turn", turn)] {
        let late = rig.act(Level::Write, action, None, input).await;
        assert!(
            matches!(late, Err(Error::Conflict { .. })),
            "{action}: {late:?}"
        );
    }
    assert_eq!(rig.records("about")[0].text("people"), "with dana");
}

#[tokio::test]
async fn whoever_had_a_key_is_remembered_until_there_is_a_new_one() {
    let rig = sealed().await;
    let had = async || {
        let said = rig.act(Level::Read, "open", None, json!({})).await.unwrap();
        let all = said["keys"]["holders"].as_array().unwrap().clone();
        let lee = all.into_iter().find(|one| one["user"] == "lee");
        lee.map(|one| (one["gen"].clone(), one["had"].clone()))
    };
    let knock = async |key: &str| {
        rig.act_as("lee", Level::Read, "knock", None, json!({ "key": key }))
            .await
            .unwrap()
    };
    knock(OTHER).await;
    assert_eq!(had().await, Some((Value::Null, Value::Null)));
    let input =
        json!({ "user": "lee", "key": OTHER, "box": "b", "people": "p2", "seen": "p1", "gen": 1 });
    rig.act(Level::Write, "let_in", None, input).await.unwrap();
    assert_eq!(had().await, Some((json!(1), json!(1))));
    // With another key they have no box, and still know what was in the last one.
    knock(KEY).await;
    assert_eq!(had().await, Some((Value::Null, json!(1))));
    // Nor does taking something back make anybody forget.
    let lee = rig.records("holder").into_iter().find(|it| it.id == "lee");
    let gone = Edit {
        before: lee,
        after: None,
    };
    let nobody = rig.cx_for(Caller::nobody());
    assert!(Vaults.check(&nobody, &[gone]).await.is_err());
    let turn =
        json!({ "gen": 1, "boxes": { "sam": "s" }, "link": "l", "people": "x", "seen": "p2" });
    rig.act(Level::Write, "turn", None, turn).await.unwrap();
    assert_eq!(had().await, None);
}

/// Whoever has Write can send boxes that nobody opens, with or without a key. The
/// vault would be lost with everything in it.
#[tokio::test]
async fn a_new_key_that_nobody_has_can_be_taken_back() {
    let rig = sealed().await;
    let write = |generation: i64, id: &str| {
        let entry = json!([{ "id": id, "show": "a", "hide": "b" }]);
        json!({ "gen": generation, "entries": entry })
    };
    rig.act(Level::Write, "write", None, write(1, ID))
        .await
        .unwrap();
    let turn =
        json!({ "gen": 1, "boxes": { "sam": "x" }, "link": "x", "people": "x", "seen": "p1" });
    rig.act(Level::Write, "turn", None, turn.clone())
        .await
        .unwrap();
    let link = rig.records("link").pop().unwrap();
    let back = || Edit {
        before: Some(link.clone()),
        after: None,
    };
    let nobody = || rig.cx_for(Caller::nobody());
    assert_eq!(Vaults.check(&nobody(), &[back()]).await, Ok(()));
    let turn_of = Vaults.manifest().kinds[0]
        .action("turn")
        .unwrap()
        .undo
        .clone();
    assert_eq!(turn_of, Undo::Automatic);
    // Not once something needs it, unless that goes as well.
    rig.act(Level::Write, "write", None, write(2, "fedcba9876543210"))
        .await
        .unwrap();
    assert!(Vaults.check(&nobody(), &[back()]).await.is_err());
    let new = rig.records("entry").into_iter();
    let new = new.filter(|it| it.number("gen") == Some(2));
    let mut both = vec![back()];
    both.extend(new.map(|it| Edit {
        before: Some(it),
        after: None,
    }));
    assert_eq!(both.len(), 2);
    assert_eq!(Vaults.check(&nobody(), &both).await, Ok(()));
}

#[tokio::test]
async fn it_waits_for_nobody() {
    // A device that was away would have to keep a password until it is back.
    for action in &Vaults.manifest().kinds[0].actions {
        assert!(!action.can_wait, "{} waits on a device", action.id);
    }
}
