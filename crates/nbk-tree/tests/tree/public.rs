//! Links that show one thing to anybody who has them.

use crate::stage::{Stage, browser};
use nbk_core::{Accounts, Caller, Core, Error, Level, OPERATIONS, Op, op};
use nbk_driver::{Value, json};

const NO: Error = Error::NoAccess { needs: Level::Read };

/// Makes a link, and is somebody who opens it.
async fn open(stage: &Stage, maker: &Caller, input: Value) -> (Caller, Value) {
    let made = stage.ok(maker, "make_link", input).await;
    let key = made["key"].as_str().unwrap();
    // A door that does not think of links lets nobody in with one.
    assert_eq!(stage.tree.enter(key, None).await, Err(Error::SignedOut));
    (stage.tree.open_link(key).await.unwrap(), made)
}

/// A folder with a file, a closed folder and an open one in it.
async fn office() -> Stage {
    let stage = Stage::new().await;
    for (at, name, kind) in [
        ("/", "work", "folder"),
        ("/", "other", "folder"),
        ("/work", "a.txt", "text"),
        ("/work", "deep", "folder"),
        ("/work/deep", "b.txt", "text"),
        ("/work", "pay", "folder"),
        ("/work/pay", "c.txt", "text"),
    ] {
        stage.make(at, name, kind).await;
    }
    let limit = json!({ "ref": "/work/pay", "on": true });
    stage.ok(&stage.dana, "limit", limit).await;
    let write = |text: &str| json!({ "ref": "/work/a.txt", "text": text });
    stage.ok(&stage.dana, "write", write("before")).await;
    stage.ok(&stage.dana, "write", write("now")).await;
    stage
}

#[tokio::test(flavor = "multi_thread")]
async fn a_link_shows_one_thing_and_what_is_in_it() {
    let stage = office().await;
    let (anybody, _) = open(&stage, &stage.dana, json!({ "ref": "/work" })).await;
    // Dana can open what is limited, and it does not go along. What the link leads
    // to is the top for whoever has it.
    assert_eq!(stage.names(&anybody, "/").await, ["a.txt", "deep"]);
    assert_eq!(stage.names(&anybody, "/deep").await, ["b.txt"]);
    let read = json!({ "ref": "/a.txt" });
    assert_eq!(stage.ok(&anybody, "read", read).await["text"], "now");
    let get = op::Get {
        r#ref: "/a.txt".parse().unwrap(),
    };
    let entry = nbk_core::ask(&stage.tree, &anybody, get).await.unwrap();
    assert_eq!(entry.level, Some(Level::Read));
    // Neither who works here nor what is above it.
    assert_eq!(entry.changed_by, None);
    assert_eq!(entry.above.len(), 1);
    assert_eq!(entry.above[0].name, "work");
    let mut closed = Vec::new();
    for at in [
        "/",
        "/other",
        "/work/pay",
        "/work/pay/c.txt",
        "/avatars/dana",
    ] {
        let get = json!({ "ref": at });
        closed.push(stage.ok(&stage.dana, "get", get).await["ref"].clone());
    }
    for at in closed {
        for id in ["get", "list", "read"] {
            let got = stage.run(&anybody, id, json!({ "ref": at })).await;
            assert_eq!(got, Err(NO), "{id} {at}");
        }
    }
    // The paths of everybody else mean nothing here.
    for at in ["/work", "/other", "/pay/d.txt", "/avatars/dana"] {
        let got = stage.run(&anybody, "get", json!({ "ref": at })).await;
        got.unwrap_err();
    }
    // What it said before is nobody's business.
    let past = json!({ "ref": "/a.txt", "rev": 1 });
    assert_eq!(stage.run(&anybody, "read", past.clone()).await, Err(NO));
    let read = serde_json::from_value(past).unwrap();
    let opened = stage.tree.open(&anybody, read).await;
    assert_eq!(opened.map(drop), Err(NO));
    // In the trash it is gone.
    stage
        .ok(&stage.dana, "trash", json!({ "ref": "/work/a.txt" }))
        .await;
    assert_eq!(stage.names(&anybody, "/").await, ["deep"]);
    stage
        .run(&anybody, "read", json!({ "ref": "/a.txt" }))
        .await
        .unwrap_err();

    // One file alone is the top as well.
    let (anybody, _) = open(&stage, &stage.dana, json!({ "ref": "/work/deep/b.txt" })).await;
    let get = stage.ok(&anybody, "get", json!({ "ref": "/" })).await;
    assert_eq!((&get["name"], &get["above"]), (&json!("b.txt"), &json!([])));
}

/// Whoever adds an operation does not have to think of links.
#[tokio::test(flavor = "multi_thread")]
async fn a_link_can_do_nothing_else() {
    let stage = office().await;
    let (anybody, _) = open(&stage, &stage.dana, json!({ "ref": "/work" })).await;
    let mut tried = 0;
    for about in OPERATIONS {
        if ["get", "list", "read", "watch"].contains(&about.id) {
            continue;
        }
        let inputs = [
            json!({}),
            json!({ "ref": "/" }),
            json!({ "ref": "/a.txt", "text": "mine" }),
            json!({ "in": "/", "name": "mine" }),
            json!({ "text": "a" }),
            json!({ "user": "dana" }),
        ];
        for input in inputs {
            let Ok(op) = Op::parse(about.id, input) else {
                continue;
            };
            tried += 1;
            let got = stage.tree.run(&anybody, op.into()).await;
            assert_eq!(got.map(drop), Err(NO), "{}", about.id);
        }
    }
    assert!(tried > 40, "only {tried}");
    let watch = op::Watch {
        on: vec![],
        after: None,
    };
    let got = stage.tree.watch(&anybody, watch).await;
    assert_eq!(got.map(drop), Err(Error::SignedOut));
}

/// A driver would take a stranger for whoever made the link. So it is not asked:
/// not about a record, not about what it lists, and not about all of it.
#[tokio::test(flavor = "multi_thread")]
async fn a_link_asks_no_driver() {
    let stage = office().await;
    let list = stage.make("/work", "list", "list").await;
    let call =
        |action: &str, input: Value| json!({ "ref": list, "action": action, "input": input });
    let add = call("add", json!({ "title": "lawyer" }));
    let made = stage.ok(&stage.dana, "call", add).await;
    let mark = call("read_to", json!({ "at": 3 }));
    stage.ok(&stage.dana, "call", mark).await;
    let thing = format!("{list}#thing/{}", made["reply"].as_str().unwrap());
    let parts = [
        thing.clone(),
        format!("{list}#thing/nothing"),
        format!("{list}#mark/here"),
        format!("{list}#mark/{}/here", stage.dana.user),
        format!("{list}/log"),
        "/work/list/log".into(),
        "/list/log/old.txt".into(),
    ];
    for to in ["/work", &list] {
        let (anybody, _) = open(&stage, &stage.dana, json!({ "ref": to })).await;
        for at in &parts {
            for op in ["get", "list", "read"] {
                let got = stage.run(&anybody, op, json!({ "ref": at })).await;
                let closed = [Err(NO), Err(Error::not_found(at.as_str()))];
                // Only a path may say that nothing is there. An ID may not.
                assert!(
                    closed[..if at.contains('#') { 1 } else { 2 }].contains(&got),
                    "{op} {at}: {got:?}"
                );
            }
        }
        for op in ["list", "read"] {
            let got = stage.run(&anybody, op, json!({ "ref": list })).await;
            assert!(got.is_err(), "{op}: {got:?}");
        }
        // That it is there may be seen, like any other thing in the folder.
        stage.ok(&anybody, "get", json!({ "ref": list })).await;
    }
    stage
        .ok(&stage.dana, "get_record", json!({ "ref": thing }))
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn only_an_admin_opens_something_to_everybody() {
    let stage = office().await;
    let sam = stage.person("Sam").await;
    stage.share("/work", "sam", "write").await;
    let link = json!({ "ref": "/work" });
    let no = Err(Error::NoAccess {
        needs: Level::Admin,
    });
    assert_eq!(stage.run(&sam, "make_link", link.clone()).await, no);
    // An AI can do what its avatar can, and no more.
    let bot = stage.avatar("Bot").await;
    stage.share("/work", "bot", "write").await;
    assert_eq!(stage.run(&bot, "make_link", link.clone()).await, no);
    stage.share("/work", "bot", "admin").await;
    let ai = stage.ai(&stage.dana, None).await;
    for ai in [&bot, &ai] {
        let (anybody, _) = open(&stage, ai, link.clone()).await;
        assert_eq!(stage.names(&anybody, "/").await, ["a.txt", "deep"]);
    }
    // Nor is there another way to one, or to a larger one.
    let new = json!({ "name": "x", "kind": "link", "level": "read" });
    let got = stage.run(&stage.dana, "connect", new).await;
    assert!(matches!(got, Err(Error::BadInput { .. })), "{got:?}");
    let (anybody, made) = open(&stage, &stage.dana, link).await;
    for more in [json!({ "only": ["/"] }), json!({ "level": "write" })] {
        let mut set = more;
        set["id"] = made["connection"]["id"].clone();
        let got = stage.run(&stage.dana, "set_connection", set).await;
        assert!(matches!(got, Err(Error::Refused { .. })), "{got:?}");
    }
    assert_eq!(stage.names(&anybody, "/").await, ["a.txt", "deep"]);
}

/// An AI is out once it is cut off. A link that it made is not a way to stay.
#[tokio::test(flavor = "multi_thread")]
async fn a_link_ends_with_the_ai_that_made_it() {
    for (op, input) in [
        ("take_way_in", json!({ "way": "mcp" })),
        ("take_way_in", json!({ "way": "mcp", "to": "other" })),
        ("set_connection", json!({ "on": false })),
        ("connect", json!({ "name": "Another", "kind": "mcp" })),
    ] {
        let stage = office().await;
        let other = json!({ "name": "Other" });
        stage.ok(&stage.dana, "add_avatar", other).await;
        let ai = stage.ai(&stage.dana, None).await;
        let (its, _) = open(&stage, &ai, json!({ "ref": "/work" })).await;
        let (own, _) = open(&stage, &stage.dana, json!({ "ref": "/work" })).await;
        let mut input = input;
        if op == "set_connection" {
            input["id"] = json!(ai.connection);
        }
        stage.ok(&stage.dana, op, input.clone()).await;
        let look = async |who| stage.run(who, "list", json!({ "ref": "/" })).await;
        assert_eq!(look(&its).await, Err(Error::SignedOut), "{op} {input}");
        look(&own).await.unwrap();
        let access = json!({ "ref": "/work" });
        let access = stage.ok(&stage.dana, "get_access", access).await;
        assert_eq!(access["links"].as_array().unwrap().len(), 1, "{access}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_link_ends() {
    let stage = office().await;
    let sam = stage.person("Sam").await;
    stage.share("/work", "sam", "admin").await;
    let out = Err(Error::SignedOut);
    let look = async |anybody: &Caller| {
        let got = stage.run(anybody, "get", json!({ "ref": "/" })).await;
        got.map(drop)
    };

    let until = stage.now() + 1000;
    let short = json!({ "ref": "/work", "until": until });
    let (short, _) = open(&stage, &sam, short).await;
    let (long, made) = open(&stage, &sam, json!({ "ref": "/work", "name": "Press" })).await;
    look(&short).await.unwrap();
    stage.wait(1000);
    assert_eq!(look(&short).await, out);

    // Whoever is Admin sees it, also deeper in, and can end what others made.
    let links = async |who: &Caller, at: &str| {
        let access = stage.ok(who, "get_access", json!({ "ref": at })).await;
        access["links"].clone()
    };
    let all = links(&stage.dana, "/work/deep").await;
    assert_eq!(all.as_array().unwrap().len(), 1, "{all}");
    assert_eq!(
        (
            &all[0]["name"],
            &all[0]["by"]["name"],
            &all[0]["to"]["name"]
        ),
        (&json!("Press"), &json!("Sam"), &json!("work"))
    );
    assert_eq!(links(&stage.dana, "/work/pay").await, json!([]));
    let lee = stage.person("Lee").await;
    stage.share("/work", "lee", "write").await;
    assert_eq!(links(&lee, "/work").await, json!([]));
    let end = json!({ "ref": "/work", "id": made["connection"]["id"] });
    stage.run(&lee, "end_link", end.clone()).await.unwrap_err();
    stage.ok(&stage.dana, "end_link", end).await;
    assert_eq!(look(&long).await, out);
    let key = made["key"].as_str().unwrap();
    assert_eq!(stage.tree.open_link(key).await.map(drop), out);
    // And no other key opens anything here.
    let own = stage
        .tree
        .admit(&stage.dana.user, browser())
        .await
        .unwrap()
        .1;
    assert_eq!(stage.tree.open_link(&own).await.map(drop), out);

    // Ada decides about one folder in it, and is not told what is above that.
    let ada = stage.person("Ada").await;
    stage.share("/work/deep", "ada", "admin").await;
    let (_, _) = open(&stage, &sam, json!({ "ref": "/work" })).await;
    let all = links(&ada, "/work/deep").await;
    assert_eq!(
        (&all[0]["name"], &all[0]["to"]),
        (&json!("A link"), &Value::Null)
    );
    // Whoever is turned off lets nobody in, and it is not listed as if they did.
    let turn = |on: bool| json!({ "user": "sam", "on": on });
    stage.ok(&stage.dana, "turn_avatar", turn(false)).await;
    assert_eq!(links(&stage.dana, "/work").await, json!([]));
    stage.ok(&stage.dana, "turn_avatar", turn(true)).await;
    assert_ne!(links(&stage.dana, "/work").await, json!([]));

    // It lets nobody in any more once Sam could not make one.
    let (last, _) = open(&stage, &sam, json!({ "ref": "/work" })).await;
    look(&last).await.unwrap();
    stage.share("/work", "sam", "write").await;
    assert_eq!(look(&last).await, out);
    assert_eq!(links(&stage.dana, "/work").await, json!([]));
}

/// Nobody decided that strangers are on the list of a limited folder.
#[tokio::test(flavor = "multi_thread")]
async fn a_link_does_not_follow_into_a_limited_folder() {
    let stage = office().await;
    let look = async |anybody: &Caller| {
        let got = stage.run(anybody, "get", json!({ "ref": "/" })).await;
        got.map(drop)
    };
    let out = Err(Error::SignedOut);
    let deep = stage
        .ok(&stage.dana, "get", json!({ "ref": "/work/deep" }))
        .await;
    let deep = deep["ref"].clone();
    let (anybody, _) = open(&stage, &stage.dana, json!({ "ref": deep })).await;
    let to = |at: &str| json!({ "ref": deep, "to": at });
    // Anywhere else it goes along.
    stage.ok(&stage.dana, "move", to("/other")).await;
    look(&anybody).await.unwrap();
    stage.ok(&stage.dana, "move", to("/work/pay")).await;
    assert_eq!(look(&anybody).await, out);
    stage.ok(&stage.dana, "move", to("/other")).await;
    look(&anybody).await.unwrap();
    // The same if the folder it is in gets a list, or it gets one itself.
    for at in [json!("/other"), deep.clone()] {
        let limit = |on| json!({ "ref": at, "on": on });
        stage.ok(&stage.dana, "limit", limit(true)).await;
        assert_eq!(look(&anybody).await, out, "{at}");
        stage.ok(&stage.dana, "limit", limit(false)).await;
        look(&anybody).await.unwrap();
    }
    // Whoever makes one inside of a limited folder means it.
    let (anybody, _) = open(&stage, &stage.dana, json!({ "ref": "/work/pay/c.txt" })).await;
    look(&anybody).await.unwrap();
}

/// Others see that something is there and closed. A stranger does not: not by
/// guessing a name, not by how full a page is, and not by a number.
#[tokio::test(flavor = "multi_thread")]
async fn a_link_does_not_say_that_something_is_closed() {
    let stage = office().await;
    let (anybody, _) = open(&stage, &stage.dana, json!({ "ref": "/work" })).await;
    // What is closed and what was never there get the same answer.
    for op in ["get", "list", "read"] {
        for (closed, never) in [("/pay", "/bay"), ("/pay/c.txt", "/bay/c.txt")] {
            let ask = async |at: &str| {
                let got = stage.run(&anybody, op, json!({ "ref": at })).await;
                format!("{:?}", got.map(drop)).replace(at, "")
            };
            assert_eq!(ask(closed).await, ask(never).await, "{op} {closed}");
        }
    }
    // A page that is not full is the last one, however much was left out of it.
    for name in ["b1", "b2", "e1", "e2", "f1"] {
        stage.make("/work", name, "folder").await;
    }
    for name in ["b1", "b2", "e2"] {
        let limit = json!({ "ref": format!("/work/{name}"), "on": true });
        stage.ok(&stage.dana, "limit", limit).await;
    }
    let open = ["a.txt", "deep", "e1", "f1"];
    for limit in 1..=6 {
        let (mut all, mut after) = (Vec::new(), Value::Null);
        loop {
            let ask = json!({ "ref": "/", "limit": limit, "after": after });
            let page = stage.ok(&anybody, "list", ask).await;
            let items = page["items"].as_array().unwrap();
            all.extend(items.iter().map(|it| it["name"].clone()));
            after = page["next"].clone();
            if after.is_null() {
                break;
            }
            assert_eq!(items.len(), limit, "a gap in {page}");
            assert_eq!(after, items[limit - 1]["name"]);
        }
        assert_eq!(all, open, "{limit} at a time");
    }
}

/// How often something changed is its history, in one number.
#[tokio::test(flavor = "multi_thread")]
async fn a_link_does_not_count_changes() {
    let stage = office().await;
    let list = stage.make("/work", "list", "list").await;
    for title in ["one", "two", "three"] {
        let add = json!({ "ref": list, "action": "add", "input": { "title": title } });
        stage.ok(&stage.dana, "call", add).await;
    }
    let (anybody, _) = open(&stage, &stage.dana, json!({ "ref": "/work" })).await;
    let page = stage.ok(&anybody, "list", json!({ "ref": "/" })).await;
    let mut all = page["items"].as_array().unwrap().clone();
    assert_eq!(all.len(), 3);
    for at in ["/", "/a.txt", "/list"] {
        all.push(stage.ok(&anybody, "get", json!({ "ref": at })).await);
    }
    all.push(stage.ok(&anybody, "read", json!({ "ref": "/a.txt" })).await);
    for it in all {
        assert_eq!(
            (&it["rev"], &it["inside"]),
            (&Value::Null, &Value::Null),
            "{it}"
        );
    }
}

/// A shortcut that was thrown out leads nowhere for whoever cannot take it out
/// again, also if they kept its ID.
#[tokio::test(flavor = "multi_thread")]
async fn a_shortcut_in_the_trash_leads_nowhere() {
    let stage = office().await;
    let to = json!({ "to": "/work/a.txt", "in": "/work", "name": "short" });
    let short = stage.ok(&stage.dana, "link", to).await["ref"].clone();
    let (anybody, _) = open(&stage, &stage.dana, json!({ "ref": "/work" })).await;
    let lee = stage.person("Lee").await;
    stage.share("/work", "lee", "read").await;
    let read = json!({ "ref": short });
    for who in [&anybody, &lee] {
        assert_eq!(stage.ok(who, "read", read.clone()).await["text"], "now");
    }
    stage.ok(&stage.dana, "trash", read.clone()).await;
    for who in [&anybody, &lee] {
        let got = stage.run(who, "read", read.clone()).await;
        assert!(matches!(got, Err(Error::NotFound { .. })), "{got:?}");
    }
}

/// Taking back what was done since does not open again what somebody closed.
#[tokio::test(flavor = "multi_thread")]
async fn undo_does_not_bring_a_link_back() {
    let stage = office().await;
    let (anybody, made) = open(&stage, &stage.dana, json!({ "ref": "/work" })).await;
    let before = stage.now();
    stage.wait(10);
    let end = json!({ "ref": "/work", "id": made["connection"]["id"] });
    stage.ok(&stage.dana, "end_link", end).await;
    for change in 0..200 {
        let _ = stage
            .run(&stage.dana, "undo", json!({ "changes": [change] }))
            .await;
    }
    let since = json!({ "ref": "/", "since": before });
    let _ = stage.run(&stage.dana, "undo_since", since).await;
    let got = stage.run(&anybody, "get", json!({ "ref": "/" })).await;
    assert_eq!(got.map(drop), Err(Error::SignedOut));
    let key = made["key"].as_str().unwrap();
    let again = stage.tree.open_link(key).await;
    assert_eq!(again.map(drop), Err(Error::SignedOut));
}
