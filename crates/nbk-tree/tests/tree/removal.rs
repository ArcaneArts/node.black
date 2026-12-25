//! Removing a user: where their things go, what ends, and taking it back.

use crate::stage::{Stage, browser};
use nbk_core::{Accounts, Caller, Core, Error, Level, Op, Request, op};
use nbk_driver::{Value, json};

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_owned()
}

fn names(all: &Value) -> Vec<String> {
    let all = all.as_array().unwrap().iter();
    all.map(|one| text(&one["name"])).collect()
}

struct Office {
    stage: Stage,
    sam: Caller,
    lee: Caller,
}

/// Sam has a folder with things in it, runs a project, shares some of it, and
/// has connected an AI to an avatar.
async fn office() -> Office {
    let stage = Stage::new().await;
    let (sam, lee) = (stage.person("Sam").await, stage.person("Lee").await);
    stage.make("/", "work", "folder").await;
    stage.make("/work", "legal", "folder").await;
    stage.share("/work/legal", "sam", "admin").await;
    stage.share("/work", "sam", "write").await;
    for (name, words) in [("diary.txt", "Dear diary"), ("old.txt", "gone")] {
        let new = json!({ "in": "/avatars/sam", "name": name, "text": words });
        stage.ok(&sam, "create", new).await;
    }
    let old = json!({ "ref": "/avatars/sam/old.txt" });
    stage.ok(&sam, "trash", old).await;
    let trip = json!({ "in": "/avatars/sam", "name": "trip", "kind": "folder" });
    stage.ok(&sam, "create", trip).await;
    let share = json!({ "ref": "/avatars/sam/trip", "user": "lee", "level": "write" });
    stage.ok(&sam, "share", share).await;
    let private = json!({ "in": "/avatars/lee", "name": "private", "kind": "folder" });
    stage.ok(&lee, "create", private).await;
    let share = json!({ "ref": "/avatars/lee/private", "user": "sam", "level": "admin" });
    stage.ok(&lee, "share", share).await;
    Office { stage, sam, lee }
}

fn remove(to: &str) -> Value {
    json!({ "user": "sam", "to": to })
}

#[tokio::test(flavor = "multi_thread")]
async fn what_they_had_goes_to_somebody_and_nothing_is_lost() {
    let Office { stage, sam, lee } = office().await;
    let ada = stage.person("Ada").await;
    let diary = stage.ok(&sam, "get", json!({ "ref": "/avatars/sam/diary.txt" }));
    let diary = text(&diary.await["ref"]);
    // Ada can look into Lee's whole folder. That does not open what Sam had.
    let share = json!({ "ref": "/avatars/lee", "user": "ada", "level": "read" });
    stage.ok(&lee, "share", share).await;

    let preview = json!({ "user": "sam", "to": "lee", "preview": true });
    let said = stage.ok(&stage.dana, "remove_avatar", preview).await;
    assert_eq!(said["things"], 2);
    assert_eq!(said["folder"], json!(null));
    assert_eq!(names(&said["admin_of"]), ["legal"]);
    assert_eq!(said["shares"], 3);
    assert_eq!(said["connections"], 1);
    // It was only a preview.
    assert_eq!(
        stage.level(&sam, "/avatars/sam/diary.txt").await.unwrap(),
        "admin"
    );

    let done = stage.ok(&stage.dana, "remove_avatar", remove("lee")).await;
    assert_eq!(names(&done["admin_of"]), ["legal"]);
    // The folder is in Lee's own folder, and closed to Dana as well.
    let folder = stage.names(&lee, "/avatars/lee").await;
    assert_eq!(folder, ["From Sam", "private"]);
    assert_eq!(done["folder"]["level"], json!(null));
    assert_eq!(
        stage.names(&lee, "/avatars/lee/From Sam").await,
        ["diary.txt", "trip"]
    );
    let read = stage.ok(&lee, "read", json!({ "ref": diary })).await;
    assert_eq!(read["text"], "Dear diary", "a ref to it stopped working");
    assert_eq!(stage.level(&ada, &diary).await, None);
    assert_eq!(stage.level(&stage.dana, &diary).await, None);
    // What was in the trash went along.
    let trash = stage.ok(&lee, "list_trash", json!({})).await;
    assert_eq!(names(&trash["items"]), ["old.txt"]);
    // Lee is Admin where Sam was, but not of more than that.
    assert_eq!(stage.level(&lee, "/work/legal").await.unwrap(), "admin");
    assert_eq!(stage.level(&lee, "/work").await, None);

    let notices = stage.ok(&lee, "notices", json!({})).await;
    let given = notices["items"].as_array().unwrap().iter();
    let given: Vec<_> = given.filter(|one| one["what"] == "transferred").collect();
    assert_eq!(given.len(), 1);
    assert_eq!(given[0]["said"]["values"]["name"], "Sam");
    assert_eq!(given[0]["name"], "From Sam");
}

#[tokio::test(flavor = "multi_thread")]
async fn whoever_is_removed_is_out_at_once() {
    let Office { stage, sam, .. } = office().await;
    let key = stage.key(&sam, "write", None).await;
    stage.avatar("Bot").await;
    let new = json!({ "user": "bot", "name": "x", "kind": "key" });
    let bot = stage.connect(&stage.dana, new).await;
    let share = json!({ "ref": "/avatars/bot", "user": "sam", "level": "admin" });
    stage.ok(&stage.dana, "share", share).await;
    // Sam still has the key of this one.
    let sams_bot = stage.ai(&sam, Some("bot")).await;
    let door = json!({ "ref": "/avatars/bot" });
    stage.ok(&sams_bot, "get", door.clone()).await;
    let mut watching = stage
        .tree
        .watch(
            &sam,
            op::Watch {
                on: vec![],
                after: None,
            },
        )
        .await
        .unwrap();

    let done = stage.ok(&stage.dana, "remove_avatar", remove("lee")).await;
    assert_eq!(names(&done["avatars"]), ["Bot"]);
    assert_eq!(done["connections"], 3);
    for (who, caller) in [("Sam", &sam), ("an AI", &key), ("the avatar", &sams_bot)] {
        let answer = stage.run(caller, "me", json!({})).await;
        assert_eq!(answer, Err(Error::SignedOut), "{who}");
    }
    // The one Dana connected goes on.
    stage.ok(&bot, "get", door).await;
    let end = async { while watching.next().await.is_some() {} };
    let end = tokio::time::timeout(std::time::Duration::from_secs(10), end).await;
    assert!(end.is_ok(), "Sam still hears what happens");

    // There is nobody with this name, and the name is free.
    assert!(stage.tree.account("sam").await.is_err());
    let share = json!({ "ref": "/work", "user": "sam", "level": "read" });
    assert!(stage.run(&stage.dana, "share", share).await.is_err());
    let second = stage.person("Sam").await;
    assert_ne!(second.user, sam.user);
    assert_eq!(stage.level(&second, "/work").await, None);
}

/// Names in history come from accounts. So those who left are still in there, for
/// whoever asks.
#[tokio::test(flavor = "multi_thread")]
async fn history_still_names_them() {
    let Office { stage, sam, .. } = office().await;
    let note = json!({ "in": "/work", "name": "note.txt", "text": "by Sam" });
    stage.ok(&sam, "create", note).await;
    let talk = json!({ "ref": "/work/note.txt", "text": "Look at this" });
    stage.ok(&sam, "comment", talk).await;
    stage.ok(&stage.dana, "remove_avatar", remove("lee")).await;
    let stage = stage.again();
    let at = json!({ "ref": "/work/note.txt" });
    let history = stage.ok(&stage.dana, "history", at.clone()).await;
    let made = history["items"].as_array().unwrap().last().unwrap().clone();
    assert_eq!(made["who"]["user"]["name"], "Sam");
    let talks = stage.ok(&stage.dana, "comments", at).await;
    assert_eq!(
        talks["items"][0]["remarks"][0]["who"]["user"]["name"],
        "Sam"
    );

    let users = stage.ok(&stage.dana, "avatars", json!({})).await;
    assert_eq!(names(&users["items"]), ["Dana", "Lee"]);
    let all = stage
        .ok(&stage.dana, "avatars", json!({ "gone": true }))
        .await;
    assert_eq!(names(&all["items"]), ["Dana", "Lee", "Sam"]);
    assert_eq!(all["items"][2]["state"], "gone");
    // Their folder is not in the list, and nobody can look into what is left.
    assert_eq!(
        stage.names(&stage.dana, "/avatars").await,
        ["dana", "lee (closed)"]
    );
    let at = json!({ "ref": format!("node:{}", sam.user) });
    let left = stage.run(&stage.dana, "get", at).await;
    assert!(left.is_err(), "{left:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn some_people_cannot_be_removed_or_given_things() {
    let Office { stage, sam, .. } = office().await;
    stage.avatar("Bot").await;
    let refused = async |who: &Caller, input: Value| {
        let answer = stage.run(who, "remove_avatar", input.clone()).await;
        assert!(answer.is_err(), "{input}");
        answer.unwrap_err()
    };
    let dana = &stage.dana;
    refused(dana, json!({ "user": "dana", "to": "lee" })).await;
    refused(dana, json!({ "user": "sam", "to": "sam" })).await;
    let off = json!({ "user": "bot", "on": false });
    stage.ok(dana, "turn_avatar", off).await;
    refused(dana, json!({ "user": "sam", "to": "bot" })).await;
    refused(dana, json!({ "user": "sam", "to": "nobody" })).await;
    let no = refused(&sam, json!({ "user": "lee", "to": "sam" })).await;
    assert_eq!(
        no,
        Error::NoAccess {
            needs: Level::Admin
        }
    );
    // Not even a key of somebody who may, if it has less.
    let ai = stage.key(dana, "write", None).await;
    let no = refused(&ai, json!({ "user": "sam", "to": "lee" })).await;
    assert_eq!(
        no,
        Error::NoAccess {
            needs: Level::Admin
        }
    );
    // It has to fit.
    let quota = json!({ "ref": "/avatars/lee", "bytes": 3 });
    stage.ok(dana, "set_quota", quota).await;
    let full = refused(dana, remove("lee")).await;
    assert!(matches!(full, Error::Full { .. }), "{full:?}");
    assert!(stage.level(&sam, "/avatars/sam/diary.txt").await.is_some());

    // Two Admins remove each other at the same moment, and one of them stays.
    stage.share("/", "sam", "admin").await;
    let (one, two) = tokio::join!(
        stage.run(dana, "remove_avatar", json!({ "user": "sam", "to": "lee" })),
        stage.run(
            &sam,
            "remove_avatar",
            json!({ "user": "dana", "to": "sam" })
        )
    );
    assert!(one.is_ok() || two.is_ok(), "{one:?} {two:?}");
    assert!(one.is_err() || two.is_err(), "{one:?} {two:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn removing_somebody_can_be_taken_back() {
    let Office { stage, sam, lee } = office().await;
    let id = sam.user.clone();
    let known = stage.tree.set_secret(&id, "browsers", json!("hash"));
    known.await.unwrap();
    let request = Request {
        op: Op::parse("remove_avatar", remove("lee")).unwrap(),
        id: Some("bye".into()),
    };
    let first = stage.tree.run(&stage.dana, request.clone()).await.unwrap();
    // Sent again, it is still done once.
    let second = stage.tree.run(&stage.dana, request).await.unwrap();
    let who = |answer| serde_json::to_value(answer).unwrap()["user"].clone();
    assert_eq!(who(first), who(second));
    assert!(stage.tree.secret(&id, "browsers").await.is_err());

    // Meanwhile Lee goes on with one of the things, and Dana gives out a share.
    let own = json!({ "ref": "/avatars/lee/From Sam/trip", "name": "our trip" });
    stage.ok(&lee, "move", own).await;
    let back = json!({ "requests": ["bye"] });
    let not_lee = stage.ok(&lee, "undo", back.clone()).await;
    assert_eq!(not_lee["changes"], json!([]));
    stage.wait(1);
    let preview = json!({ "requests": ["bye"], "preview": true });
    let said = stage.ok(&stage.dana, "undo", preview).await;
    assert_eq!(said["by"], json!([]));
    assert!(stage.tree.account("sam").await.is_err());

    let undone = stage.ok(&stage.dana, "undo", back).await;
    assert_eq!(undone["skipped"].as_array().unwrap().len(), 1, "{undone}");
    assert_eq!(undone["changes"], said["changes"]);
    assert_eq!(undone["skipped"][0]["why"]["who"]["user"]["name"], "Lee");
    // Nothing lets them in by itself. They sign in again, and are who they were.
    assert_eq!(
        stage.run(&sam, "me", json!({})).await,
        Err(Error::SignedOut)
    );
    let again = stage.tree.account("sam").await.unwrap();
    assert_eq!(again.id, id);
    assert_eq!(stage.tree.secret(&id, "browsers").await.unwrap(), "hash");
    let (_, key) = stage.tree.admit(&id, browser()).await.unwrap();
    let sam = stage.tree.enter(&key, None).await.unwrap();
    assert_eq!(stage.names(&sam, "/avatars/sam").await, ["diary.txt"]);
    let trash = stage.ok(&sam, "list_trash", json!({})).await;
    assert_eq!(names(&trash["items"]), ["old.txt"]);
    assert_eq!(stage.level(&sam, "/work").await.unwrap(), "write");
    assert_eq!(stage.level(&sam, "/work/legal").await.unwrap(), "admin");
    assert_eq!(
        stage.level(&sam, "/avatars/lee/private").await.unwrap(),
        "admin"
    );
    assert_eq!(stage.level(&lee, "/work/legal").await, None);
    // What Lee went on with is still where it was.
    assert_eq!(
        stage.names(&lee, "/avatars/lee/From Sam").await,
        ["our trip"]
    );

    // And once more, all of it this time.
    let done = json!({ "ref": "/avatars/lee/From Sam/our trip", "to": "/avatars/lee" });
    stage.ok(&lee, "move", done).await;
    stage.wait(1);
    let since = stage.now();
    stage.ok(&stage.dana, "remove_avatar", remove("lee")).await;
    assert_eq!(stage.names(&lee, "/avatars/lee").await.len(), 4);
    stage.person("Sam").await;
    let undone = stage
        .ok(&stage.dana, "undo_since", json!({ "since": since }))
        .await;
    // Only the other Sam, whom Dana made in the meantime, is left alone.
    let mut left = undone["skipped"].as_array().unwrap().iter();
    assert!(left.all(|it| it["why"]["why"] == "no_access"), "{undone}");
    let back = stage.tree.account(id.as_str()).await.unwrap();
    assert_eq!(back.handle, "sam-2", "another Sam has the name now");
}

/// Whatever still has a key of theirs is told that it was cut off, so a laptop
/// removes what it has. History says what they used, by its name.
#[tokio::test(flavor = "multi_thread")]
async fn what_they_connected_is_cut_off_and_keeps_its_name() {
    let Office { stage, sam, .. } = office().await;
    let new = json!({ "name": "Claude", "kind": "key", "level": "write" });
    let made = stage.ok(&sam, "connect", new).await;
    let key = text(&made["key"]);
    let ai = stage.tree.enter(&key, None).await.unwrap();
    let plan = json!({ "in": "/work", "name": "plan.txt", "text": "Go" });
    stage.ok(&ai, "create", plan).await;

    let request = Request {
        op: Op::parse("remove_avatar", remove("lee")).unwrap(),
        id: Some("bye".into()),
    };
    stage.tree.run(&stage.dana, request).await.unwrap();
    let nobody = stage.tree.enter("nbk_made_up", None).await;
    assert_eq!(nobody.err(), Some(Error::SignedOut));
    assert_eq!(
        stage.tree.enter(&key, None).await.err(),
        Some(Error::CutOff)
    );
    let past = json!({ "ref": "/work/plan.txt" });
    let past = stage.ok(&stage.dana, "history", past).await;
    let who = &past["items"][0]["who"];
    assert_eq!(who["user"]["name"], "Sam");
    assert_eq!(who["through"]["name"], "Claude");

    // Brought back, they still have to connect it again.
    let back = json!({ "requests": ["bye"] });
    stage.ok(&stage.dana, "undo", back).await;
    assert!(stage.tree.account("sam").await.is_ok());
    assert_eq!(
        stage.tree.enter(&key, None).await.err(),
        Some(Error::CutOff)
    );
}
