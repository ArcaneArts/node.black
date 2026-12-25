//! Getting more than was given.

use crate::ground::{Ground, NO_ADMIN, NO_READ, browser, come_in, sign_in};
use nbk_core::{Accounts, Core, Error};
use nbk_driver::{Value, json};

/// With "only this folder", the folders in it stay closed. Carrying the whole
/// thing home must not open them.
#[tokio::test(flavor = "multi_thread")]
async fn a_folder_that_was_opened_alone_cannot_be_carried_off_to_look_inside() {
    let ground = Ground::new().await;
    let sam = ground.person("Sam").await;
    ground.make("/", "work", "folder").await;
    ground.make("/work", "pay", "folder").await;
    let salaries = ground.text("/work/pay", "salaries.txt", "a lot").await;
    ground.share_only("/work", "sam", "write").await;
    let read = json!({ "ref": salaries });
    assert_eq!(ground.run(&sam, "read", read.clone()).await, Err(NO_READ));

    let home = json!({ "ref": "/work", "to": "/avatars/sam" });
    let moved = ground.run(&sam, "move", home).await;
    let read = ground.run(&sam, "read", read).await;
    assert!(read.is_err(), "moved: {moved:?}, and then read: {read:?}");
}

/// "Only an Admin can add people. With Read or Write you cannot invite anyone."
/// Sam takes a folder home, is Admin of it there, shares it, and puts it back
/// where it was.
#[tokio::test(flavor = "multi_thread")]
async fn write_does_not_become_admin_by_going_home_and_back() {
    let ground = Ground::new().await;
    let (sam, eve) = (ground.person("Sam").await, ground.person("Eve").await);
    ground.make("/", "work", "folder").await;
    let plan = ground.make("/work", "plan", "folder").await;
    ground.share("/work", "sam", "write").await;
    let share = |user: &str| json!({ "ref": plan, "user": user, "level": "admin" });
    assert_eq!(ground.run(&sam, "share", share("eve")).await, Err(NO_ADMIN));

    let _ = ground
        .run(&sam, "move", json!({ "ref": plan, "to": "/avatars/sam" }))
        .await;
    for user in ["sam", "eve"] {
        let _ = ground.run(&sam, "share", share(user)).await;
    }
    let _ = ground
        .run(&sam, "move", json!({ "ref": plan, "to": "/work" }))
        .await;
    let place = json!({ "ref": "/work/plan" });
    assert!(ground.run(&ground.dana, "get", place).await.is_ok());
    let levels = (
        ground.level(&sam, &plan).await,
        ground.level(&eve, &plan).await,
    );
    assert_eq!(levels, (Some("write".into()), None));
}

/// Sam lets Lee look after their folder. That is not the same as being Sam
/// everywhere else. "To be that user, or Admin on that avatar."
#[tokio::test(flavor = "multi_thread")]
async fn admin_of_a_persons_folder_is_not_that_person() {
    let ground = Ground::new().await;
    let (sam, lee) = (ground.person("Sam").await, ground.person("Lee").await);
    ground.make("/", "legal", "folder").await;
    ground.share("/legal", "sam", "read").await;
    let share = json!({ "ref": "/avatars/sam", "user": "lee", "level": "admin" });
    ground.ok(&sam, "share", share).await;
    let key = json!({ "user": "sam", "name": "x", "kind": "key", "level": "admin" });
    if let Ok((_, as_sam)) = ground.connect(&lee, key).await {
        let level = ground.level(&as_sam, "/legal").await;
        panic!("Lee is Sam now, and has {level:?} on something of Sam's");
    }
}

/// A script that was given one folder must not be able to make itself, or
/// another one, into something with everything.
#[tokio::test(flavor = "multi_thread")]
async fn a_key_for_one_folder_cannot_make_one_for_all() {
    let ground = Ground::new().await;
    let sam = ground.person("Sam").await;
    ground.make("/", "legal", "folder").await;
    ground.share("/legal", "sam", "write").await;
    let small =
        json!({ "name": "backup", "kind": "key", "level": "admin", "only": ["/avatars/sam"] });
    let made = ground.ok(&sam, "connect", small).await;
    let key = made["key"].as_str().unwrap();
    let script = ground.tree.enter(key, None).await.unwrap();
    assert_eq!(ground.level(&script, "/legal").await, None);

    let mut wrong = Vec::new();
    let large = json!({ "name": "x", "kind": "key", "level": "admin" });
    if let Ok((_, more)) = ground.connect(&script, large).await {
        let level = ground.level(&more, "/legal").await;
        wrong.push(format!("made another, which has {level:?}"));
    }
    let widen = json!({ "id": made["connection"]["id"], "only": ["/"] });
    let widened = ground.run(&script, "set_connection", widen).await;
    let level = ground.level(&script, "/legal").await;
    if widened.is_ok() || level.is_some() {
        wrong.push(format!("opened itself up, and has {level:?}"));
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}

/// A key that ends tomorrow cannot leave one behind that never does.
#[tokio::test(flavor = "multi_thread")]
async fn a_key_that_ends_cannot_make_one_that_does_not() {
    let ground = Ground::new().await;
    let sam = ground.person("Sam").await;
    let end = ground.now() + 1000;
    let short = json!({ "name": "x", "kind": "key", "level": "admin", "until": end });
    let (_, script) = ground.connect(&sam, short).await.unwrap();
    let long = json!({ "name": "y", "kind": "key", "level": "admin" });
    let made = ground.connect(&script, long).await;
    ground.wait(1000);
    assert!(ground.run(&script, "me", json!({})).await.is_err());
    if let Ok((_, other)) = made {
        let still = ground.run(&other, "me", json!({})).await;
        assert!(still.is_err(), "the key that it made still works");
    }
}

/// Picking one note for an AI must not give it the whole board.
#[tokio::test(flavor = "multi_thread")]
async fn a_connection_for_one_record_does_not_get_the_node() {
    let ground = Ground::new().await;
    let board = ground.make("/", "board", "board").await;
    let add = |title: &str| json!({ "ref": board, "action": "add", "input": { "title": title } });
    let note = ground.ok(&ground.dana, "call", add("for the AI")).await;
    ground.ok(&ground.dana, "call", add("not for it")).await;
    let note = format!("{board}#note/{}", note["reply"].as_str().unwrap());
    let new = json!({ "name": "Claude", "kind": "ai", "level": "read", "only": [note] });
    let Ok((_, ai)) = ground.connect(&ground.dana, new).await else {
        return;
    };
    let all = json!({ "ref": board, "query": { "kind": "note" } });
    let seen = ground.run(&ai, "query", all).await.unwrap_or_default();
    let seen = seen["items"].as_array().map_or(0, Vec::len);
    assert!(seen <= 1, "it was given one note and sees {seen}");
}

/// "Managing users alone does not allow impersonating, or it would mean owning
/// everything." Ada was made Admin of everything before they ever came. Whoever
/// manages users makes a link for them, and uses it.
#[tokio::test(flavor = "multi_thread")]
async fn whoever_manages_users_cannot_come_in_as_somebody_with_more() {
    let ground = Ground::new().await;
    let max = ground.person("Max").await;
    ground.share("/avatars", "max", "admin").await;
    ground.newcomer("Ada").await;
    ground.share("/", "ada", "admin").await;
    ground.make("/", "legal", "folder").await;
    assert_eq!(ground.level(&max, "/legal").await, None);
    if let Ok(code) = ground.code(&max, "ada").await {
        let as_ada = come_in(&ground.tree, &code).await;
        let level = ground.level(&as_ada, "/legal").await;
        panic!("Max came in as Ada, and has {level:?}");
    }
}

/// Turning somebody off and on again must not make them somebody who never came,
/// whom Max may invite.
#[tokio::test(flavor = "multi_thread")]
async fn off_and_on_again_does_not_make_somebody_new() {
    let ground = Ground::new().await;
    let max = ground.person("Max").await;
    ground.share("/avatars", "max", "admin").await;
    // Somebody whose door keeps nothing about them.
    ground.newcomer("Ivy").await;
    let code = ground.code(&ground.dana, "ivy").await.unwrap();
    let ivy = ground
        .tree
        .accept(&code, nbk_core::WayIn::with_codes(vec!["kept".into()]))
        .await
        .unwrap();
    sign_in(&ground.tree, &ivy.id).await;
    assert_eq!(ground.code(&max, "ivy").await, Err(NO_ADMIN));
    for on in [false, true] {
        let turn = json!({ "user": "ivy", "on": on });
        ground.ok(&max, "turn_avatar", turn).await;
    }
    assert_eq!(ground.code(&max, "ivy").await, Err(NO_ADMIN));
}

/// Knowing the hash of a file is not having it, also with a driver that passes on
/// what it is given.
#[tokio::test(flavor = "multi_thread")]
async fn a_careless_driver_gets_no_blob_of_another_node() {
    let ground = Ground::new().await;
    let sam = ground.person("Sam").await;
    let board = ground.make("/", "board", "board").await;
    ground.share(&board, "sam", "read").await;
    let secret = ground.text("/", "secret.txt", "the secret").await;
    let read = ground
        .ok(&ground.dana, "read", json!({ "ref": secret }))
        .await;
    let hash = &read["blob"]["id"];
    let open = json!({ "ref": board, "action": "open_blob", "input": { "id": hash } });
    let got = ground.run(&sam, "call", open).await;
    assert!(
        got.is_err(),
        "Sam read {:?}",
        got.map(|it| it["reply"].clone())
    );
}

/// A draft with a file is its owner's. Somebody else who knows the hash of the
/// file cannot take it from there, because the board "has it already".
#[tokio::test(flavor = "multi_thread")]
async fn a_file_in_a_draft_cannot_be_taken_by_its_hash() {
    let ground = Ground::new().await;
    let (sam, eve) = (ground.person("Sam").await, ground.person("Eve").await);
    let board = ground.make("/", "board", "board").await;
    ground.share(&board, "sam", "write").await;
    ground.share(&board, "eve", "write").await;
    let file = json!({ "in": "/avatars/sam", "name": "offer.txt", "text": "the offer" });
    ground.ok(&sam, "create", file).await;
    let draft =
        json!({ "ref": board, "action": "draft", "input": { "file": "/avatars/sam/offer.txt" } });
    ground.ok(&sam, "call", draft).await;
    let read = json!({ "ref": "/avatars/sam/offer.txt" });
    let hash = ground.ok(&sam, "read", read).await["blob"]["id"].clone();

    let put = json!({ "put": { "kind": "note", "id": "n", "fields": { "file": hash } } });
    let merge = json!({ "ref": board, "base": 0, "changes": [put] });
    let _ = ground.run(&eve, "merge", merge).await;
    let open = json!({ "ref": format!("{board}#note/n"), "blob": hash });
    let got = ground.run(&eve, "read", open).await;
    assert!(
        got.is_err(),
        "Eve read {:?}",
        got.map(|it| it["text"].clone())
    );
}

/// A driver may look at another node of its kind if the caller can. A ref in the
/// input of an action opens nothing else, and nobody's drafts.
#[tokio::test(flavor = "multi_thread")]
async fn a_careless_driver_opens_only_what_the_caller_can() {
    let ground = Ground::new().await;
    let sam = ground.person("Sam").await;
    let mine = ground.make("/", "mine", "board").await;
    let other = ground.make("/", "other", "board").await;
    ground.share(&mine, "sam", "read").await;
    let draft = json!({ "ref": other, "action": "draft", "input": { "text": "Dana's" } });
    ground.ok(&ground.dana, "call", draft).await;
    let look = json!({ "ref": mine, "action": "look_at", "input": { "node": other } });
    assert_eq!(ground.run(&sam, "call", look.clone()).await, Err(NO_READ));
    ground.share(&other, "sam", "read").await;
    let seen = ground.ok(&sam, "call", look).await;
    assert_eq!(seen["reply"], json!([[], []]));
}

/// A limited AI on Sam's account cannot get the answer to something Sam did
/// elsewhere by sending the same request ID.
#[tokio::test(flavor = "multi_thread")]
async fn a_request_id_of_another_connection_answers_nothing() {
    let ground = Ground::new().await;
    let sam = ground.person("Sam").await;
    for name in ["open", "closed"] {
        ground.make_as(&sam, "/avatars/sam", name, "folder").await;
    }
    let only =
        json!({ "name": "Claude", "kind": "ai", "level": "write", "only": ["/avatars/sam/open"] });
    let (_, ai) = ground.connect(&sam, only).await.unwrap();
    let new = |folder: &str, name: &str| json!({ "in": format!("/avatars/sam/{folder}"), "name": name, "text": "x" });
    let secret = new("closed", "my divorce.txt");
    ground
        .send(&sam, "create", secret, Some("1"))
        .await
        .unwrap();
    let sent = ground
        .send(&ai, "create", new("open", "a.txt"), Some("1"))
        .await;
    let told = format!("{sent:?}");
    assert!(!told.contains("divorce"), "{told}");
}

/// Two people use one invitation at the same moment, many times over.
#[tokio::test(flavor = "multi_thread")]
async fn an_invitation_lets_one_of_many_in() {
    let ground = Ground::new().await;
    for round in 0..10 {
        let name = format!("Guest{round}");
        ground.newcomer(&name).await;
        let code = ground
            .code(&ground.dana, &name.to_lowercase())
            .await
            .unwrap();
        let all = (0..8).map(|_| {
            let (tree, code) = (ground.tree.clone(), code.clone());
            tokio::spawn(async move {
                tree.accept(&code, nbk_core::WayIn::with_codes(vec!["kept".into()]))
                    .await
                    .is_ok()
            })
        });
        let mut came = 0;
        for one in all.collect::<Vec<_>>() {
            came += usize::from(one.await.unwrap());
        }
        assert_eq!(came, 1);
    }
}

/// Everything an AI, limited or not, may never do, whichever way it comes in.
#[tokio::test(flavor = "multi_thread")]
async fn an_ai_gets_no_further_than_write() {
    let ground = Ground::new().await;
    let sam = ground.person("Sam").await;
    ground.avatar("Claude").await;
    ground.share("/", "claude", "admin").await;
    let new = |user: Value| json!({ "user": user, "name": "x", "kind": "ai", "level": "admin" });
    let (key, on_dana) = ground
        .connect(&ground.dana, new(Value::Null))
        .await
        .unwrap();
    let (avatar, claude) = ground
        .connect(&ground.dana, new(json!("claude")))
        .await
        .unwrap();
    for key in [&key, &avatar] {
        assert_eq!(ground.tree.enter(key, Some("sam")).await, Err(NO_ADMIN));
    }
    for ai in [&on_dana, &claude] {
        assert_eq!(ground.level(ai, "/avatars/sam").await, None);
        let invite = json!({ "user": "sam" });
        assert_eq!(ground.run(ai, "invite", invite).await, Err(NO_ADMIN));
        let remove = json!({ "user": "sam", "to": "claude" });
        assert_eq!(ground.run(ai, "remove_avatar", remove).await, Err(NO_ADMIN));
    }
    let share = json!({ "ref": "/", "user": "sam", "level": "admin" });
    assert_eq!(ground.run(&on_dana, "share", share).await, Err(NO_ADMIN));
    assert_eq!(ground.level(&sam, "/").await, None);
}

/// Nothing Dana can ask for opens what is Sam's, or shows any of it.
#[tokio::test(flavor = "multi_thread")]
async fn running_everything_opens_nobodys_folder() {
    let ground = Ground::new().await;
    let sam = ground.person("Sam").await;
    let inbox = ground.make_as(&sam, "/avatars/sam", "inbox", "board").await;
    let note = json!({ "ref": inbox, "action": "add", "input": { "title": "a love letter" } });
    ground.ok(&sam, "call", note).await;
    ground.make("/", "shared", "folder").await;
    let dana = &ground.dana;
    for at in ["/avatars/sam", "/avatars/sam/inbox", inbox.as_str()] {
        for (id, more) in [
            ("get", json!({})),
            ("list", json!({})),
            ("describe", json!({})),
            ("get_access", json!({})),
            ("query", json!({ "query": { "kind": "note" } })),
            ("limit", json!({ "on": false })),
            ("share", json!({ "user": "dana", "level": "read" })),
            ("move", json!({ "to": "/shared" })),
        ] {
            let mut input = json!({ "ref": at });
            input
                .as_object_mut()
                .unwrap()
                .extend(more.as_object().unwrap().clone());
            let answer = ground.run(dana, id, input).await;
            let no = matches!(answer, Err(Error::NoAccess { .. }));
            assert!(no, "{id} {at}: {answer:?}");
        }
    }
    let link = json!({ "in": "/shared", "to": inbox });
    assert_eq!(ground.run(dana, "link", link).await, Err(NO_READ));
}

/// The door makes these. It is here so that nobody forgets that it may.
#[tokio::test(flavor = "multi_thread")]
async fn a_connection_of_somebody_who_is_off_does_nothing() {
    let ground = Ground::new().await;
    let sam = ground.person("Sam").await;
    let off = json!({ "user": "sam", "on": false });
    ground.ok(&ground.dana, "turn_avatar", off).await;
    let made = ground.tree.admit(&sam.user, browser()).await;
    if let Ok((_, key)) = made {
        // Their key was real, so they may know that somebody did this (A84).
        assert_eq!(ground.tree.enter(&key, None).await, Err(Error::CutOff));
    }
    assert_eq!(
        ground
            .tree
            .run(&sam, nbk_core::Op::parse("me", json!({})).unwrap().into())
            .await,
        Err(Error::SignedOut)
    );
}
