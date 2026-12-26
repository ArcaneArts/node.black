//! How things look to everybody: a color, an emoji or a picture, and folders that say
//! whether there is anything in them.

use crate::stage::Stage;
use nbk_core::{Accounts, Caller, Core, Error, Event, Level, Op, op};
use nbk_driver::{Value, json};
use std::io::Read;

const NO: Error = Error::NoAccess { needs: Level::Read };

/// A picture that says how wide and high it is, and has some more in it.
fn png(side: u32, more: usize) -> Vec<u8> {
    let mut out = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
    out.extend(side.to_be_bytes());
    out.extend(side.to_be_bytes());
    out.resize(out.len() + more, 7);
    out
}

async fn upload(stage: &Stage, who: &Caller, bytes: Vec<u8>) -> String {
    let op = Op::parse("upload", json!({})).unwrap();
    let bytes = Box::new(std::io::Cursor::new(bytes));
    let answer = stage.tree.send(who, op.into(), bytes).await;
    let answer = serde_json::to_value(answer.unwrap()).unwrap();
    answer["id"].as_str().unwrap().to_owned()
}

async fn picture(stage: &Stage, who: &Caller, at: &str, blob: &str) -> Result<Vec<u8>, Error> {
    let read = serde_json::from_value(json!({ "ref": at, "blob": blob })).unwrap();
    let (_, mut bytes) = stage.tree.open(who, read).await?;
    let mut out = Vec::new();
    bytes.read_to_end(&mut out).unwrap();
    Ok(out)
}

async fn get(stage: &Stage, who: &Caller, at: &str) -> Value {
    stage.ok(who, "get", json!({ "ref": at })).await
}

/// Whether a folder says that there is something in it, by itself and in the list of the
/// folder it is in.
async fn filled(stage: &Stage, who: &Caller, folder: &str, name: &str) -> Value {
    let own = get(stage, who, &format!("{folder}/{name}")).await["filled"].clone();
    let at = if folder.is_empty() { "/" } else { folder };
    let page = stage.ok(who, "list", json!({ "ref": at })).await;
    let items = page["items"].as_array().unwrap();
    let listed = items.iter().find(|it| it["name"] == name).unwrap();
    assert_eq!(listed["filled"], own, "{folder}/{name}");
    own
}

/// The one that matters most: a folder never tells anybody of something that a list of
/// it would not.
#[tokio::test(flavor = "multi_thread")]
async fn a_folder_with_only_what_is_hidden_is_empty() {
    let stage = Stage::new().await;
    let sam = stage.person("Sam").await;
    for (at, name, kind) in [
        ("/", "work", "folder"),
        ("/work", "secret", "folder"),
        ("/work/secret", "pay", "folder"),
        ("/work", "open", "folder"),
        ("/work/open", "a.txt", "text"),
        ("/work", "bare", "folder"),
    ] {
        stage.make(at, name, kind).await;
    }
    stage.share("/work", "sam", "read").await;
    let limit = json!({ "ref": "/work/secret/pay", "on": true });
    stage.ok(&stage.dana, "limit", limit).await;
    let made = stage
        .ok(&stage.dana, "make_link", json!({ "ref": "/work" }))
        .await;
    let link = stage.tree.open_link(made["key"].as_str().unwrap()).await;
    let link = link.unwrap();

    // Somebody with a link does not hear of what is closed, in a list or in this.
    assert_eq!(stage.names(&link, "/secret").await, Vec::<String>::new());
    assert_eq!(filled(&stage, &link, "", "secret").await, false);
    assert_eq!(filled(&stage, &link, "", "open").await, true);
    assert_eq!(filled(&stage, &link, "", "bare").await, false);
    // Sam sees in the folder that there is something, and closed. So this says no more
    // than that, and what is in the closed one is not told.
    assert_eq!(stage.names(&sam, "/work/secret").await, ["pay (closed)"]);
    assert_eq!(filled(&stage, &sam, "/work", "secret").await, true);
    let page = stage
        .ok(&sam, "list", json!({ "ref": "/work/secret" }))
        .await;
    let closed = &page["items"][0];
    assert_eq!(
        (&closed["filled"], &closed["look"]),
        (&Value::Null, &Value::Null)
    );
    assert_eq!(filled(&stage, &stage.dana, "/work", "secret").await, true);

    // In the trash there is only what somebody could take out again.
    stage
        .ok(&stage.dana, "trash", json!({ "ref": "/work/secret" }))
        .await;
    let page = stage.ok(&stage.dana, "list_trash", json!({})).await;
    assert_eq!(page["items"][0]["filled"], true);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_folder_is_full_from_the_first_thing_to_the_last() {
    let stage = Stage::new().await;
    let sam = stage.person("Sam").await;
    let boats = stage.make("/", "boats", "folder").await;
    let other = stage.make("/", "other", "folder").await;
    stage.share(&boats, "sam", "write").await;
    let is = async |name: &str| filled(&stage, &stage.dana, "", name).await;
    assert_eq!(is("boats").await, false);

    let on = op::Watch {
        on: vec![],
        after: None,
    };
    let mut hears = stage.tree.watch(&stage.dana, on).await.unwrap();
    let file = stage.make(&boats, "a.txt", "text").await;
    assert_eq!(is("boats").await, true);
    assert_eq!(get(&stage, &sam, &boats).await["filled"], true);
    // A file is in nothing's way.
    assert_eq!(get(&stage, &sam, &file).await["filled"], Value::Null);

    // The last one goes: to the trash, back, to another folder, and for good.
    stage.ok(&sam, "trash", json!({ "ref": file })).await;
    assert_eq!(is("boats").await, false);
    stage.ok(&sam, "restore", json!({ "ref": file })).await;
    assert_eq!(is("boats").await, true);
    let to = json!({ "ref": file, "to": other });
    stage.ok(&stage.dana, "move", to).await;
    assert_eq!(
        (is("boats").await, is("other").await),
        (json!(false), json!(true))
    );
    // Whoever has both on a screen hears which one it left.
    let id = |at: &str| at.strip_prefix("node:").unwrap().to_owned();
    let left = loop {
        let Some(event) = hears.next().await else {
            panic!("nobody said that it was moved")
        };
        if let Event::Changed { parent, from, .. } = event
            && from.is_some()
        {
            break (parent.unwrap().to_string(), from.unwrap().to_string());
        }
    };
    assert_eq!(left, (id(&other), id(&boats)));
    stage.ok(&stage.dana, "trash", json!({ "ref": file })).await;
    stage
        .ok(&stage.dana, "delete", json!({ "ref": file }))
        .await;
    assert_eq!(is("other").await, false);
}

#[tokio::test(flavor = "multi_thread")]
async fn everybody_sees_the_color_and_only_write_changes_it() {
    let stage = Stage::new().await;
    let (sam, lee) = (stage.person("Sam").await, stage.person("Lee").await);
    let boats = stage.make("/", "boats", "folder").await;
    let note = stage.make(&boats, "a.txt", "text").await;
    stage.share(&boats, "sam", "write").await;
    let teal = json!({ "hue": 180, "saturation": 100 });
    let ask = json!({ "ref": boats, "color": teal, "emoji": "⛵" });
    let entry = stage.ok(&sam, "customize", ask.clone()).await;
    let look = json!({ "color": teal, "emoji": "⛵", "picture": null });
    assert_eq!(entry["look"], look);
    for who in [&sam, &stage.dana] {
        assert_eq!(get(&stage, who, &boats).await["look"], look);
    }
    // Not what is in it.
    assert_eq!(get(&stage, &sam, &note).await["look"], Value::Null);

    // Lee cannot even look, and with Read nobody changes it.
    assert_eq!(stage.run(&lee, "customize", ask.clone()).await, Err(NO));
    stage.share(&boats, "lee", "read").await;
    let needs = Level::Write;
    let refused = stage.run(&lee, "customize", ask).await;
    assert_eq!(refused, Err(Error::NoAccess { needs }));
    assert_eq!(get(&stage, &lee, &boats).await["look"], look);

    // What is left out stays, and nothing of it is nothing at all.
    let gray = json!({ "ref": boats, "color": { "hue": 9, "saturation": 0 } });
    let entry = stage.ok(&sam, "customize", gray).await;
    assert_eq!(
        entry["look"],
        json!({ "color": null, "emoji": "⛵", "picture": null })
    );
    let entry = stage
        .ok(&sam, "customize", json!({ "ref": boats, "emoji": "" }))
        .await;
    assert_eq!(entry["look"], Value::Null);
    // Doing nothing is no change.
    let again = stage
        .ok(&sam, "customize", json!({ "ref": boats, "emoji": "" }))
        .await;
    assert_eq!(again["rev"], entry["rev"]);

    // What has no place for it, and what makes no sense.
    for wrong in [
        json!({ "ref": boats, "color": { "hue": 360, "saturation": 5 } }),
        json!({ "ref": boats, "color": { "hue": 5, "saturation": 101 } }),
        json!({ "ref": boats, "emoji": "boat" }),
        json!({ "ref": boats, "emoji": "⛵", "picture": "0".repeat(64) }),
    ] {
        let answer = stage.run(&stage.dana, "customize", wrong.clone()).await;
        let no = matches!(answer, Err(Error::BadInput { .. } | Error::Refused { .. }));
        assert!(no, "{wrong}: {answer:?}");
    }
    // An avatar has a picture of its own.
    let own = json!({ "ref": "/avatars/sam", "emoji": "⛵" });
    let own = stage.run(&sam, "customize", own).await;
    assert!(matches!(own, Err(Error::Refused { .. })), "{own:?}");
    stage.ok(&sam, "trash", json!({ "ref": note })).await;
    let thrown = json!({ "ref": note, "emoji": "⛵" });
    let thrown = stage.run(&sam, "customize", thrown).await;
    assert!(matches!(thrown, Err(Error::Refused { .. })), "{thrown:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_picture_is_small_safe_and_only_for_whoever_sees_the_thing() {
    let stage = Stage::new().await;
    let (sam, lee) = (stage.person("Sam").await, stage.person("Lee").await);
    let boats = stage.make("/", "boats", "folder").await;
    let other = stage.make("/", "other", "folder").await;
    stage.share(&boats, "sam", "write").await;
    stage.share(&other, "sam", "write").await;
    let bytes = png(256, 5000);
    let blob = upload(&stage, &sam, bytes.clone()).await;
    let before = get(&stage, &stage.dana, &boats).await["total"]
        .as_u64()
        .unwrap();
    let set = json!({ "ref": boats, "picture": blob });
    let entry = stage.ok(&sam, "customize", set.clone()).await;
    assert_eq!(entry["look"]["picture"], blob.as_str());
    // It takes up room like anything else.
    let total = entry["total"].as_u64().unwrap();
    assert_eq!(total - before, bytes.len() as u64);

    assert_eq!(
        picture(&stage, &sam, &boats, &blob).await,
        Ok(bytes.clone())
    );
    assert_eq!(picture(&stage, &lee, &boats, &blob).await, Err(NO));
    // Its name gives it to nobody anywhere else.
    let elsewhere = picture(&stage, &sam, &other, &blob).await;
    assert!(
        matches!(elsewhere, Err(Error::NotFound { .. })),
        "{elsewhere:?}"
    );
    let steals = json!({ "ref": other, "picture": blob });
    let steals = stage.run(&stage.dana, "customize", steals).await;
    assert!(matches!(steals, Err(Error::BadInput { .. })), "{steals:?}");

    // Whoever has a link sees it as well, and nothing else that has a name.
    let made = stage
        .ok(&stage.dana, "make_link", json!({ "ref": boats }))
        .await;
    let link = stage.tree.open_link(made["key"].as_str().unwrap()).await;
    let link = link.unwrap();
    assert_eq!(picture(&stage, &link, "/", &blob).await, Ok(bytes.clone()));
    let guess = picture(&stage, &link, "/", &"0".repeat(64)).await;
    assert_eq!(guess, Err(NO));

    for (wrong, why) in [
        (
            b"<svg xmlns='http://www.w3.org/2000/svg' onload='x()'/>".to_vec(),
            "a page",
        ),
        (png(256, 256 * 1024), "too many bytes"),
        (png(20_000, 10), "too wide"),
        (png(0, 10), "no size"),
        (b"\x89PNG\r\n\x1a\n".to_vec(), "only the start"),
        (vec![], "nothing"),
    ] {
        let blob = upload(&stage, &sam, wrong).await;
        let set = json!({ "ref": boats, "picture": blob });
        let answer = stage.run(&sam, "customize", set).await;
        assert!(
            matches!(answer, Err(Error::BadInput { .. })),
            "{why}: {answer:?}"
        );
    }

    // An emoji takes its place. The picture stays for whoever takes that back, and is
    // not shown any more. After a new start all of it is the same.
    let boat = json!({ "ref": boats, "emoji": "⛵" });
    let boat = stage.ok(&sam, "customize", boat).await;
    assert_eq!(
        boat["look"],
        json!({ "color": null, "emoji": "⛵", "picture": null })
    );
    assert_eq!(boat["total"].as_u64(), Some(before));
    assert!(picture(&stage, &sam, &boats, &blob).await.is_err());
    let stage = stage.again();
    let past = stage.ok(&sam, "history", json!({ "ref": boats })).await;
    let back = json!({ "changes": [past["items"][0]["change"]] });
    let done = stage.ok(&sam, "undo", back).await;
    assert_eq!(done["skipped"], json!([]), "{done}");
    assert_eq!(picture(&stage, &sam, &boats, &blob).await, Ok(bytes));

    // It does not fit where there is no room.
    let sized = json!({ "ref": other, "bytes": 1000 });
    stage.ok(&stage.dana, "set_quota", sized).await;
    let large = upload(&stage, &sam, png(100, 2000)).await;
    let full = json!({ "ref": other, "picture": large });
    let full = stage.run(&sam, "customize", full).await;
    assert!(matches!(full, Err(Error::Full { .. })), "{full:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_past_says_who_did_it_and_each_can_be_taken_back() {
    let stage = Stage::new().await;
    let sam = stage.person("Sam").await;
    let boats = stage.make("/", "boats", "folder").await;
    let cars = stage.make("/", "cars", "folder").await;
    for at in [&boats, &cars] {
        stage.share(at, "sam", "write").await;
    }
    let red = json!({ "hue": 24, "saturation": 82 });
    let asked = |id: &str| Some(id.to_owned());
    // Several at once are several requests, taken back together.
    for (request, at, more) in [
        ("a", &boats, json!({ "color": red })),
        ("b", &cars, json!({ "color": red })),
        ("c", &boats, json!({ "emoji": "⛵" })),
    ] {
        let mut input = more;
        input["ref"] = json!(at);
        let op = Op::parse("customize", input).unwrap();
        let ask = nbk_core::Request {
            op,
            id: asked(request),
        };
        stage.wait(1000);
        stage.tree.run(&sam, ask.clone()).await.unwrap();
        // An answer that got lost is asked for again, and nothing is done twice.
        stage.tree.run(&sam, ask).await.unwrap();
    }
    let past = stage
        .ok(&stage.dana, "history", json!({ "ref": boats }))
        .await;
    let items = past["items"].as_array().unwrap();
    let said = |i: usize| {
        (
            &items[i]["what"],
            &items[i]["said"][0]["text"],
            &items[i]["who"]["user"]["name"],
        )
    };
    assert_eq!(
        said(0),
        (&json!("look"), &json!("gave it {emoji}"), &json!("Sam"))
    );
    assert_eq!(
        said(1),
        (&json!("look"), &json!("changed its color"), &json!("Sam"))
    );
    assert_eq!(items[0]["said"][0]["values"], json!({ "emoji": "⛵" }));
    assert_eq!(items[0]["can_undo"], true);

    let back = json!({ "requests": ["a", "b", "c"] });
    let done = stage.ok(&sam, "undo", back).await;
    assert_eq!(
        (done["changes"].as_array().unwrap().len(), &done["skipped"]),
        (3, &json!([]))
    );
    for at in [&boats, &cars] {
        assert_eq!(get(&stage, &sam, at).await["look"], Value::Null);
    }

    // What somebody else chose since stays, and moving it is not in the way.
    let one = stage
        .ok(&sam, "customize", json!({ "ref": boats, "color": red }))
        .await;
    stage
        .ok(&sam, "move", json!({ "ref": boats, "name": "ships" }))
        .await;
    let number = stage.ok(&sam, "history", json!({ "ref": boats })).await;
    let mine = number["items"][1]["change"].clone();
    let blue = json!({ "ref": boats, "color": { "hue": 255, "saturation": 88 } });
    stage.ok(&stage.dana, "customize", blue).await;
    let done = stage.ok(&sam, "undo", json!({ "changes": [mine] })).await;
    assert!(
        done["skipped"][0]["why"]
            .to_string()
            .contains("changed_since"),
        "{done}"
    );
    assert_eq!(get(&stage, &sam, &boats).await["look"]["color"]["hue"], 255);
    assert!(one["rev"].as_i64() > Some(0));
}

/// A link shows a thing in a second place, and looks the way it is given there.
#[tokio::test(flavor = "multi_thread")]
async fn a_link_has_its_own_look() {
    let stage = Stage::new().await;
    let boats = stage.make("/", "boats", "folder").await;
    stage.make("/", "work", "folder").await;
    let link = json!({ "to": boats, "in": "/work" });
    let link = stage.ok(&stage.dana, "link", link).await["ref"].clone();
    stage
        .ok(
            &stage.dana,
            "customize",
            json!({ "ref": link, "emoji": "⛵" }),
        )
        .await;
    assert_eq!(get(&stage, &stage.dana, &boats).await["look"], Value::Null);
    let list = json!({ "ref": "/work" });
    let page = stage.ok(&stage.dana, "list", list).await;
    assert_eq!(page["items"][0]["look"]["emoji"], "⛵");
    // Its picture is one of the link, and not of what it leads to.
    let bytes = png(64, 100);
    let blob = upload(&stage, &stage.dana, bytes.clone()).await;
    let set = json!({ "ref": link, "picture": blob });
    stage.ok(&stage.dana, "customize", set).await;
    let link = link.as_str().unwrap();
    assert_eq!(picture(&stage, &stage.dana, link, &blob).await, Ok(bytes));
    assert!(picture(&stage, &stage.dana, &boats, &blob).await.is_err());
}

/// Sam asks for what is so already, and does not get the answer. Dana changes it, and
/// then Sam's program asks again.
#[tokio::test(flavor = "multi_thread")]
async fn asking_again_takes_nothing_from_somebody_else() {
    let stage = Stage::new().await;
    let sam = stage.person("Sam").await;
    let boats = stage.make("/", "boats", "folder").await;
    stage.share(&boats, "sam", "admin").await;
    let twice = |op: &str, input: Value| {
        let op = Op::parse(op, input).unwrap();
        let mut ask: nbk_core::Request = op.into();
        ask.id = Some("the same one, asked twice".into());
        ask
    };
    let none = || twice("customize", json!({ "ref": boats, "emoji": "" }));
    stage.tree.run(&sam, none()).await.unwrap();
    let boat = json!({ "ref": boats, "emoji": "⛵" });
    stage.ok(&stage.dana, "customize", boat).await;
    stage.tree.run(&sam, none()).await.unwrap();
    assert_eq!(get(&stage, &sam, &boats).await["look"]["emoji"], "⛵");

    let mut same = twice("move", json!({ "ref": boats, "name": "boats" }));
    same.id = Some("another one, asked twice".into());
    let again = Op::parse("move", json!({ "ref": boats, "name": "boats" })).unwrap();
    let mut again: nbk_core::Request = again.into();
    again.id = same.id.clone();
    stage.tree.run(&sam, same).await.unwrap();
    let ships = json!({ "ref": boats, "name": "ships" });
    stage.ok(&stage.dana, "move", ships).await;
    stage.tree.run(&sam, again).await.unwrap();
    assert_eq!(get(&stage, &sam, &boats).await["name"], "ships");
}

/// A list shows the pictures of all that is in it. Whoever looks at it has opened none
/// of them. And a picture that a thing had before is there already.
#[tokio::test(flavor = "multi_thread")]
async fn a_picture_in_a_list_is_nothing_that_was_opened() {
    let stage = Stage::new().await;
    let sam = stage.person("Sam").await;
    let boats = stage.make("/", "boats", "folder").await;
    stage.share(&boats, "sam", "write").await;
    let blob = upload(&stage, &sam, png(64, 80_000)).await;
    let set = json!({ "ref": boats, "picture": blob });
    stage.ok(&sam, "customize", set.clone()).await;
    picture(&stage, &sam, &boats, &blob).await.unwrap();
    let who = stage.ok(&stage.dana, "opened", json!({ "ref": boats }));
    assert_eq!(who.await["items"], json!([]));

    let boat = json!({ "ref": boats, "emoji": "⛵" });
    stage.ok(&sam, "customize", boat).await;
    let sized = json!({ "ref": boats, "bytes": 100_000 });
    stage.ok(&stage.dana, "set_quota", sized).await;
    let again = upload(&stage, &sam, png(64, 80_000)).await;
    assert_eq!(again, blob);
    stage.ok(&sam, "customize", set).await;
}
