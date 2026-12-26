//! The trash, history, undo, the logs and quotas.

use crate::ground::{Ground, NO_READ};
use nbk_core::Error;
use nbk_driver::{Level, Value, json};

/// Everything in a list, over all its pages.
async fn all(ground: &Ground, who: &nbk_core::Caller, id: &str, input: Value) -> Vec<Value> {
    let (mut out, mut after) = (Vec::new(), Value::Null);
    loop {
        let mut ask = input.clone();
        ask["after"] = after.clone();
        let page = ground.ok(who, id, ask).await;
        out.extend(page["items"].as_array().unwrap().iter().cloned());
        // The list of changes counts on, and says whether there is more.
        let next = match id {
            "changes" => page["last"].clone(),
            _ => page["next"].clone(),
        };
        if next.is_null() || page["more"] == json!(false) {
            return out;
        }
        after = next;
    }
}

/// An AI that Sam gave one folder asks what Sam opened, and hears about
/// everything else Sam has.
#[tokio::test(flavor = "multi_thread")]
async fn a_small_ai_does_not_hear_what_its_owner_opened() {
    let ground = Ground::new().await;
    let sam = ground.person("Sam").await;
    ground
        .make_as(&sam, "/avatars/sam", "for the AI", "folder")
        .await;
    let new = json!({ "in": "/avatars/sam", "name": "my divorce.txt", "text": "x" });
    ground.ok(&sam, "create", new).await;
    let read = json!({ "ref": "/avatars/sam/my divorce.txt" });
    ground.ok(&sam, "read", read).await;
    let new = json!({ "name": "Claude", "kind": "key", "level": "read", "only": ["/avatars/sam/for the AI"] });
    let (_, ai) = ground.connect(&sam, new).await.unwrap();
    let told = ground.run(&ai, "opened_by", json!({})).await;
    let told = format!("{told:?}");
    assert!(!told.contains("divorce"), "{told}");
}

/// Sam opened a file once and cannot any more. What it is called now is not for
/// Sam to know.
#[tokio::test(flavor = "multi_thread")]
async fn what_you_opened_once_does_not_tell_its_new_name() {
    let ground = Ground::new().await;
    let sam = ground.person("Sam").await;
    let file = ground.text("/", "plan.txt", "x").await;
    ground.share(&file, "sam", "read").await;
    ground.ok(&sam, "read", json!({ "ref": file })).await;
    ground.unshare(&file, "sam").await;
    let rename = json!({ "ref": file, "name": "letting Sam go.txt" });
    ground.ok(&ground.dana, "move", rename).await;
    let told = ground.ok(&sam, "opened_by", json!({})).await.to_string();
    assert!(!told.contains("letting Sam go"), "{told}");
}

/// Dana runs the avatar. Sam gave it something of their own, and it opened that. Dana
/// cannot, and is not told that there is anything.
#[tokio::test(flavor = "multi_thread")]
async fn whoever_runs_an_avatar_does_not_hear_what_others_gave_it() {
    let ground = Ground::new().await;
    let sam = ground.person("Sam").await;
    ground.avatar("Claude").await;
    let new = json!({ "user": "claude", "name": "x", "kind": "key", "level": "read" });
    let (_, ai) = ground.connect(&ground.dana, new).await.unwrap();
    let mut refs = Vec::new();
    for (folder, who) in [("/avatars/sam", &sam), ("/", &ground.dana)] {
        let new = json!({ "in": folder, "name": "plan.txt", "text": "x" });
        let made = ground.ok(who, "create", new).await;
        let at = made["entry"]["ref"].as_str().unwrap().to_owned();
        let give = json!({ "ref": at, "user": "claude", "level": "read" });
        ground.ok(who, "share", give).await;
        ground.ok(&ai, "read", json!({ "ref": at })).await;
        refs.push(at);
    }
    let ask = json!({ "user": "claude" });
    let told = ground.ok(&ground.dana, "opened_by", ask).await;
    let items = told["items"].as_array().unwrap();
    assert_eq!(items.len(), 1, "{told}");
    assert_eq!(items[0]["ref"], refs[1].as_str(), "{told}");
}

/// Undo takes numbers of changes, and those are easy to guess. Nora asks what
/// would happen to all of them.
#[tokio::test(flavor = "multi_thread")]
async fn undo_does_not_tell_what_others_did() {
    let ground = Ground::new().await;
    let (nora, sam) = (ground.person("Nora").await, ground.person("Sam").await);
    let diary = ground.make_as(&sam, "/avatars/sam", "diary", "board").await;
    let note = json!({ "ref": diary, "action": "add", "input": { "title": "x" } });
    ground.ok(&sam, "call", note).await;
    let numbers: Vec<i64> = (0..100).collect();
    for (id, input) in [
        ("undo", json!({ "changes": numbers, "preview": true })),
        (
            "undo_since",
            json!({ "since": 0, "user": "sam", "preview": true }),
        ),
    ] {
        let told = ground.ok(&nora, id, input).await;
        let skipped = told["skipped"].as_array().unwrap();
        let diaries = skipped.iter().filter(|one| one["ref"] == json!(diary));
        assert_eq!(
            diaries.count(),
            0,
            "{id} tells Nora what Sam did in a diary, and how often"
        );
    }
}

/// "Only someone with Admin on the folder above can set a quota, so nobody lifts
/// their own." Not with undo either.
#[tokio::test(flavor = "multi_thread")]
async fn nobody_lifts_their_own_quota_with_undo() {
    let ground = Ground::new().await;
    let sam = ground.person("Sam").await;
    ground.make("/", "team", "folder").await;
    ground.share("/team", "sam", "admin").await;
    let quota = json!({ "ref": "/team", "bytes": 10 });
    ground.ok(&ground.dana, "set_quota", quota).await;
    let large = json!({ "in": "/team", "name": "a.txt", "text": "x".repeat(100) });
    let full = ground.run(&sam, "create", large.clone()).await;
    assert!(matches!(full, Err(Error::Full { .. })), "{full:?}");

    let history = all(&ground, &sam, "history", json!({ "ref": "/team" })).await;
    let mut settings = history.iter().filter(|it| it["what"] == "settings");
    let set = settings.next().unwrap()["change"].clone();
    ground.ok(&sam, "undo", json!({ "changes": [set] })).await;
    let still = ground.run(&sam, "create", large).await;
    assert!(matches!(still, Err(Error::Full { .. })), "{still:?}");
}

/// A quota also counts for what arrives by moving.
#[tokio::test(flavor = "multi_thread")]
async fn a_quota_is_not_only_for_what_is_new() {
    let ground = Ground::new().await;
    let sam = ground.person("Sam").await;
    ground.make("/", "work", "folder").await;
    ground.share("/work", "sam", "write").await;
    let quota = json!({ "ref": "/avatars/sam", "bytes": 10 });
    ground.ok(&ground.dana, "set_quota", quota).await;
    let large = json!({ "in": "/work", "name": "a.txt", "text": "x".repeat(100) });
    ground.ok(&sam, "create", large).await;
    let home = json!({ "ref": "/work/a.txt", "to": "/avatars/sam" });
    let moved = ground.run(&sam, "move", home).await;
    let total = ground
        .ok(&sam, "get", json!({ "ref": "/avatars/sam" }))
        .await["total"]
        .clone();
    assert!(moved.is_err(), "{total} bytes in a folder for 10");
}

/// "The names of the folders above it stay hidden."
#[tokio::test(flavor = "multi_thread")]
async fn no_error_names_a_folder_above() {
    let ground = Ground::new().await;
    let sam = ground.person("Sam").await;
    ground.make("/", "buying Acme", "folder").await;
    let notes = ground.make("/buying Acme", "notes", "folder").await;
    let file = ground.text("/buying Acme/notes", "a.txt", "x").await;
    ground.share(&notes, "sam", "write").await;
    let mut told = Vec::new();
    let quota = |bytes: Value| json!({ "ref": "/buying Acme", "bytes": bytes });
    ground.ok(&ground.dana, "set_quota", quota(json!(1))).await;
    let ways = [
        ("create", json!({ "in": notes, "name": "b", "text": "x" })),
        ("write", json!({ "ref": file, "text": "xx" })),
        ("move", json!({ "ref": file, "name": "c.txt" })),
        ("trash", json!({ "ref": file })),
        ("restore", json!({ "ref": file })),
    ];
    for (id, input) in &ways {
        let answer = ground.run(&sam, id, input.clone()).await;
        told.push(format!("full, {id}: {answer:?}"));
    }
    ground
        .ok(&ground.dana, "set_quota", quota(Value::Null))
        .await;
    let away = json!({ "ref": "/buying Acme" });
    ground.ok(&ground.dana, "trash", away).await;
    for (id, input) in &ways {
        let answer = ground.run(&sam, id, input.clone()).await;
        told.push(format!("in the trash, {id}: {answer:?}"));
    }
    told.retain(|answer| answer.contains("Acme"));
    assert!(told.is_empty(), "{}", told.join("\n"));
}

/// Admin with "only this folder" does not reach into the folders in it. Deleting
/// for good what one cannot even open would be the end of somebody else's work.
#[tokio::test(flavor = "multi_thread")]
async fn nobody_deletes_for_good_what_is_closed_to_them() {
    let ground = Ground::new().await;
    let ada = ground.person("Ada").await;
    ground.make("/", "work", "folder").await;
    ground.make("/work", "pay", "folder").await;
    let salaries = ground.text("/work/pay", "salaries.txt", "a lot").await;
    ground.share_only("/work", "ada", "admin").await;
    let read = json!({ "ref": salaries });
    assert_eq!(ground.run(&ada, "read", read.clone()).await, Err(NO_READ));
    let work = json!({ "ref": ground.ok(&ada, "get", json!({ "ref": "/work" })).await["ref"] });
    let _ = ground.run(&ada, "trash", work.clone()).await;
    let deleted = ground.run(&ada, "delete", work).await;
    let left = ground.run(&ground.dana, "read", read).await;
    assert!(left.is_ok(), "delete said {deleted:?}, and now: {left:?}");
}

/// `total` keeps quiet about a folder with something closed in it. So does what
/// it takes up.
#[tokio::test(flavor = "multi_thread")]
async fn what_a_folder_takes_up_does_not_tell_what_is_closed_in_it() {
    let ground = Ground::new().await;
    let ada = ground.person("Ada").await;
    ground.make("/", "work", "folder").await;
    ground.make("/work", "pay", "folder").await;
    ground.share_only("/work", "ada", "admin").await;
    let salaries = "x".repeat(1234);
    ground.text("/work/pay", "salaries.txt", &salaries).await;
    let usage = ground
        .run(&ada, "get_usage", json!({ "ref": "/work" }))
        .await;
    let told = format!("{usage:?}");
    assert!(!told.contains("1234"), "{told}");
}

/// "Everybody else: it is gone." The size of a folder says that something is in
/// its trash, and how large it is.
#[tokio::test(flavor = "multi_thread")]
async fn a_total_does_not_count_what_is_gone_for_you() {
    let ground = Ground::new().await;
    let rita = ground.person("Rita").await;
    ground.make("/", "work", "folder").await;
    let file = ground.text("/work", "a.txt", &"x".repeat(1000)).await;
    ground.share("/work", "rita", "read").await;
    ground
        .ok(&ground.dana, "trash", json!({ "ref": file }))
        .await;
    let get = json!({ "ref": file });
    let gone = ground.run(&rita, "get", get).await;
    assert!(matches!(gone, Err(Error::NotFound { .. })), "{gone:?}");
    let work = ground.ok(&rita, "get", json!({ "ref": "/work" })).await;
    assert_eq!(work["total"], 0);
    // Whoever can take it out again sees that it still takes room.
    let work = json!({ "ref": "/work" });
    let work = ground.ok(&ground.dana, "get", work).await;
    assert_eq!(work["total"], 1000);
}

/// It is gone in every other way as well.
#[tokio::test(flavor = "multi_thread")]
async fn what_is_in_the_trash_is_gone_in_every_way() {
    let ground = Ground::new().await;
    let rita = ground.person("Rita").await;
    ground.make("/", "work", "folder").await;
    let file = ground.text("/work", "a.txt", "the old text").await;
    let board = ground.make("/work", "board", "board").await;
    let add = json!({ "ref": board, "action": "add", "input": { "title": "an old note" } });
    ground.ok(&ground.dana, "call", add).await;
    ground.share("/work", "rita", "read").await;
    let mine = ground
        .make_as(&rita, "/avatars/rita", "mine", "board")
        .await;
    for at in [&file, &board] {
        ground.ok(&ground.dana, "trash", json!({ "ref": at })).await;
    }
    let mut told = Vec::new();
    for (id, input) in [
        ("activity", json!({})),
        ("find", json!({ "kind": "board" })),
        ("list_trash", json!({})),
        ("link", json!({ "to": file, "in": "/avatars/rita" })),
        (
            "call",
            json!({ "ref": mine, "action": "add", "input": { "file": file } }),
        ),
        (
            "call",
            json!({ "ref": mine, "action": "look_at", "input": { "node": board } }),
        ),
    ] {
        let sent = format!("{id} {input}");
        let answer = ground.run(&rita, id, input).await;
        let text = answer.as_ref().map(Value::to_string).unwrap_or_default();
        let names = [file.as_str(), board.as_str(), "a.txt", "an old note"];
        if id == "call" && answer.is_ok() || names.iter().any(|name| text.contains(name)) {
            told.push(format!("{sent}: {text}"));
        }
    }
    assert!(told.is_empty(), "{}", told.join("\n"));
}

/// "Moving something later does not show its past to the Admins of its new
/// folder", and to nobody else there.
#[tokio::test(flavor = "multi_thread")]
async fn moving_something_does_not_bring_its_past_along() {
    let ground = Ground::new().await;
    let ada = ground.person("Ada").await;
    ground.make("/", "closed", "folder").await;
    ground.make("/", "work", "folder").await;
    ground.share("/work", "ada", "admin").await;
    let file = ground.text("/closed", "letting Ada go.txt", "x").await;
    let rename = json!({ "ref": file, "name": "notes.txt" });
    ground.ok(&ground.dana, "move", rename).await;
    let to = json!({ "ref": file, "to": "/work" });
    ground.ok(&ground.dana, "move", to).await;
    let mut told = Vec::new();
    for (id, input) in [
        ("activity", json!({})),
        ("activity", json!({ "under": "/work" })),
        ("history", json!({ "ref": file })),
        ("opened", json!({ "ref": "/work" })),
    ] {
        let sent = format!("{id} {input}");
        let answer = all(&ground, &ada, id, input).await;
        if json!(answer).to_string().contains("letting Ada go") {
            told.push(sent);
        }
    }
    assert!(told.is_empty(), "told by {told:?}");
}

/// A script does many things within one millisecond. A folder has another name, goes
/// to where Sam can look, and is given to Sam. What was said about the first of these
/// is not told with the last one.
#[tokio::test(flavor = "multi_thread")]
async fn what_happened_at_the_same_moment_brings_no_old_name_along() {
    let ground = Ground::new().await;
    let sam = ground.person("Sam").await;
    let folder = ground.make("/", "letting Kim go", "folder").await;
    let open = ground.make("/", "open", "folder").await;
    ground.share(&open, "sam", "read").await;
    ground.wait(10);
    // The clock stands still from here on.
    let name = json!({ "ref": folder, "name": "a plan" });
    ground.ok(&ground.dana, "move", name).await;
    let to = json!({ "ref": folder, "to": open });
    ground.ok(&ground.dana, "move", to).await;
    ground.share(&folder, "sam", "write").await;
    let history = json!({ "ref": folder, "limit": 100 });
    let told = ground.ok(&sam, "history", history.clone()).await;
    assert!(!told.to_string().contains("Kim"), "{told}");
    let whole = ground.ok(&ground.dana, "history", history.clone()).await;
    assert!(whole.to_string().contains("Kim"), "{whole}");
    // What comes later has its words.
    ground.wait(10);
    let name = json!({ "ref": folder, "name": "the plan" });
    ground.ok(&ground.dana, "move", name).await;
    let told = ground.ok(&sam, "history", history).await.to_string();
    assert!(told.contains("a plan") && !told.contains("Kim"), "{told}");
}

/// A draft is its owner's, and "is not mentioned in the activity list". Not when
/// the driver says something about it, not when it is taken back, and not in the
/// list of who opened what.
#[tokio::test(flavor = "multi_thread")]
async fn a_draft_is_in_no_list() {
    let ground = Ground::new().await;
    let sam = ground.person("Sam").await;
    let board = ground.make("/", "board", "board").await;
    ground.share(&board, "sam", "read").await;
    let lines = async || {
        let input = json!({ "user": "sam" });
        all(&ground, &ground.dana, "activity", input).await
    };
    let draft =
        |action: &str| json!({ "ref": board, "action": action, "input": { "text": "I quit" } });
    let mut told = Vec::new();
    ground.ok(&sam, "call", draft("draft_aloud")).await;
    let before = lines().await;
    if json!(before).to_string().contains("I quit") {
        told.push("activity, because the driver said so".to_owned());
    }
    ground.ok(&sam, "call", draft("draft")).await;
    let undo = json!({ "since": 0 });
    ground.ok(&sam, "undo_since", undo).await;
    if lines().await.len() > before.len() {
        told.push("activity, after Sam took it back".to_owned());
    }
    ground.ok(&sam, "call", draft("draft")).await;
    let one = json!({ "ref": format!("{board}#draft/mine") });
    ground.ok(&sam, "get_record", one).await;
    let opened = all(&ground, &ground.dana, "opened", json!({ "ref": board })).await;
    if json!(opened).to_string().contains("draft") {
        told.push("opened".to_owned());
    }
    assert!(told.is_empty(), "told by {told:?}");
}

/// "Undo by an Admin may bring back what a driver's own rules would not let
/// somebody else remove." Lee has only Write.
#[tokio::test(flavor = "multi_thread")]
async fn undo_with_write_does_not_go_around_the_rules_of_a_driver() {
    let ground = Ground::new().await;
    let lee = ground.person("Lee").await;
    let board = ground.make("/", "board", "board").await;
    ground.share(&board, "lee", "write").await;
    let sign = json!({ "ref": board, "action": "sign", "input": { "text": "I agree. Dana" } });
    let signed = ground.ok(&ground.dana, "call", sign).await;
    let id = &signed["reply"];
    let remove = json!([{ "remove": { "kind": "signed", "id": id } }]);
    let merge = json!({ "ref": board, "base": 0, "changes": remove });
    let needs = Level::Admin;
    let refused = ground.run(&lee, "merge", merge).await;
    assert_eq!(refused, Err(Error::NoAccess { needs }));
    let undo = json!({ "changes": [signed["change"]] });
    let undone = ground.run(&lee, "undo", undo).await;
    let left = json!({ "ref": format!("{board}#signed/{}", id.as_str().unwrap()) });
    let left = ground.run(&ground.dana, "get_record", left).await;
    assert!(left.is_ok(), "Lee took it back: {undone:?}");
}

/// "Undo needs what the change itself needed." With Read you may vote, so with
/// Read you may take your vote back.
#[tokio::test(flavor = "multi_thread")]
async fn your_own_vote_can_be_taken_back_with_read() {
    let ground = Ground::new().await;
    let eve = ground.person("Eve").await;
    let board = ground.make("/", "board", "board").await;
    ground.share(&board, "eve", "read").await;
    let vote = json!([{ "put": { "kind": "vote", "id": "v", "fields": { "by": eve.user, "says": "yes" } } }]);
    let merge = json!({ "ref": board, "base": 0, "changes": vote });
    ground.ok(&eve, "merge", merge).await;
    let undone = ground.ok(&eve, "undo_since", json!({ "since": 0 })).await;
    let skipped = undone["skipped"].as_array().unwrap();
    let board = skipped.iter().find(|one| one["ref"] == json!(board));
    assert_eq!(board, None);
}

/// Putting something back somewhere else, and taking a move back, are ways to
/// move. What a move may not do, they may not either.
#[tokio::test(flavor = "multi_thread")]
async fn restoring_and_undoing_open_no_more_than_moving() {
    let ground = Ground::new().await;
    let sam = ground.person("Sam").await;
    let mut wrong = Vec::new();
    for how in ["restore", "undo"] {
        let work = ground.make("/", how, "folder").await;
        ground.make(&work, "pay", "folder").await;
        let salaries = ground
            .text(&format!("/{how}/pay"), "salaries.txt", "a lot")
            .await;
        if how == "undo" {
            // It was Sam's once, and Dana moved it.
            let home = ground
                .make_as(&sam, "/avatars/sam", "theirs", "folder")
                .await;
            let share = json!({ "ref": home, "user": "dana", "level": "admin" });
            ground.ok(&sam, "share", share).await;
            let there = json!({ "ref": work, "to": home });
            ground.ok(&ground.dana, "move", there).await;
            let back = json!({ "ref": work, "to": "/" });
            ground.ok(&ground.dana, "move", back).await;
        }
        ground.share_only(&work, "sam", "write").await;
        let read = json!({ "ref": salaries });
        assert_eq!(ground.run(&sam, "read", read.clone()).await, Err(NO_READ));
        let answer = if how == "restore" {
            ground.ok(&sam, "trash", json!({ "ref": work })).await;
            let home = json!({ "ref": work, "to": "/avatars/sam" });
            ground.run(&sam, "restore", home).await
        } else {
            let history = json!({ "ref": work });
            let history = all(&ground, &sam, "history", history).await;
            let moves = history.iter().filter(|it| it["what"] == "place");
            let last = moves.map(|it| it["change"].as_i64().unwrap()).max();
            ground.run(&sam, "undo", json!({ "changes": [last] })).await
        };
        if ground.run(&sam, "read", read).await.is_ok() {
            wrong.push(format!("{how}: {answer:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Two people who run everything step down at the same moment, one of them by
/// taking back that they were let in.
#[tokio::test(flavor = "multi_thread")]
async fn undo_does_not_remove_the_last_admin_either() {
    let ground = Ground::new().await;
    let ada = ground.person("Ada").await;
    for round in 0..15 {
        let share = json!({ "ref": "/", "user": "ada", "level": "admin" });
        ground.ok(&ground.dana, "share", share).await;
        let history = json!({ "ref": "/", "limit": 1 });
        let given = ground.ok(&ada, "history", history).await;
        let given = given["items"][0]["change"].clone();
        let (one, two) = tokio::join!(
            ground.run(&ada, "undo", json!({ "changes": [given] })),
            ground.run(
                &ground.dana,
                "unshare",
                json!({ "ref": "/", "user": "dana" })
            )
        );
        let mut left = 0;
        for who in [&ground.dana, &ada] {
            left += usize::from(ground.level(who, "/").await.as_deref() == Some("admin"));
        }
        assert!(left > 0, "round {round}: {one:?} {two:?}");
        let again = json!({ "ref": "/", "user": "dana", "level": "admin" });
        if ground.level(&ada, "/").await.is_some() {
            ground.ok(&ada, "share", again).await;
            let away = json!({ "ref": "/", "user": "ada" });
            ground.ok(&ground.dana, "unshare", away).await;
        }
    }
}

/// Something was thrown away before Lee came. When it is removed for good, or
/// somebody takes back a share on it, Lee does not hear of it.
#[tokio::test(flavor = "multi_thread")]
async fn nobody_hears_of_what_was_in_the_trash_before_they_came() {
    let ground = Ground::new().await;
    let lee = ground.person("Lee").await;
    ground.make("/", "work", "folder").await;
    let file = ground.text("/work", "letting Lee go.txt", "x").await;
    ground
        .ok(&ground.dana, "trash", json!({ "ref": file }))
        .await;
    ground.share("/work", "lee", "read").await;
    let watch = nbk_core::op::Watch {
        on: vec![],
        after: None,
    };
    let mut events = nbk_core::Core::watch(&ground.tree, &lee, watch)
        .await
        .unwrap();
    ground
        .ok(&ground.dana, "delete", json!({ "ref": file }))
        .await;
    // Lee hears this for certain, and everything before it.
    ground.make("/work", "the end", "folder").await;
    let mut heard = Vec::new();
    while !heard
        .last()
        .is_some_and(|it: &String| it.contains("the end"))
    {
        heard.push(format!("{:?}", events.next().await.unwrap()));
    }
    let told = heard.iter().find(|it| it.contains("letting Lee go"));
    assert_eq!(told, None);
}

/// A ref that was kept from before says no more than "no access", also when the
/// thing went to the trash.
#[tokio::test(flavor = "multi_thread")]
async fn a_kept_ref_does_not_tell_that_something_was_thrown_away() {
    let ground = Ground::new().await;
    let sam = ground.person("Sam").await;
    let file = ground.text("/", "plan.txt", "x").await;
    let get = json!({ "ref": file });
    assert_eq!(ground.run(&sam, "get", get.clone()).await, Err(NO_READ));
    ground.ok(&ground.dana, "trash", get.clone()).await;
    assert_eq!(ground.run(&sam, "get", get).await, Err(NO_READ));
}

/// Sam opens the same file twice within a minute. After that, asking who opened
/// what has to end, and has to say it once.
#[tokio::test(flavor = "multi_thread")]
async fn the_list_of_what_was_opened_ends() {
    let ground = Ground::new().await;
    let sam = ground.person("Sam").await;
    ground.make("/", "work", "folder").await;
    let file = ground.text("/work", "plan.txt", "x").await;
    ground.share("/work", "sam", "read").await;
    for _ in 0..2 {
        ground.ok(&sam, "read", json!({ "ref": file })).await;
        ground.wait(60_000);
    }
    for (who, id, input) in [
        (&sam, "opened_by", json!({})),
        (&ground.dana, "opened", json!({ "ref": "/work" })),
        // They can open nothing of it, so nothing ever fills their page.
        (
            &ground.dana,
            "opened_by",
            json!({ "user": "sam", "through": "x" }),
        ),
    ] {
        let asked = ground.run(who, id, input);
        let answer = tokio::time::timeout(std::time::Duration::from_secs(20), asked).await;
        let Ok(answer) = answer else {
            // Its thread would keep this program from ending.
            eprintln!("{id} never ends");
            std::process::exit(1);
        };
        let items = answer.unwrap()["items"].as_array().unwrap().len();
        assert!(items <= 1, "{id} has the same line {items} times");
    }
    ground.unshare("/work", "sam").await;
    let away = json!({ "ref": file, "to": "/avatars/dana" });
    ground.ok(&ground.dana, "move", away).await;
    let new = json!({ "name": "Claude", "kind": "key", "level": "read", "only": ["/avatars/sam"] });
    let (_, ai) = ground.connect(&sam, new).await.unwrap();
    let asked = ground.run(&ai, "opened_by", json!({}));
    let answer = tokio::time::timeout(std::time::Duration::from_secs(20), asked).await;
    assert!(answer.is_ok(), "opened_by never ends");
}

/// A device may choose the ID of what it makes. Sam knew the ref of something
/// that Dana deleted for good, and takes it. Links to it and its past must not
/// become Sam's.
#[tokio::test(flavor = "multi_thread")]
async fn nobody_takes_the_id_of_something_that_was_deleted() {
    let ground = Ground::new().await;
    let sam = ground.person("Sam").await;
    ground.make("/", "closed", "folder").await;
    let old = ground
        .text("/closed", "letting Sam go.txt", "the plan")
        .await;
    let board = ground.make("/", "board", "board").await;
    ground.share(&board, "sam", "read").await;
    let about = json!({ "title": "read this", "about": old });
    let add = json!({ "ref": board, "action": "add", "input": about });
    let note = ground.ok(&ground.dana, "call", add).await["reply"].clone();
    let link = json!({ "in": "/closed", "to": old, "name": "the plan" });
    ground.ok(&ground.dana, "link", link).await;
    for op in ["trash", "delete"] {
        ground.ok(&ground.dana, op, json!({ "ref": old })).await;
    }
    // Sam saw the ref in a note that everybody can read.
    let note = json!({ "ref": format!("{board}#note/{}", note.as_str().unwrap()) });
    let note = ground.ok(&sam, "get_record", note).await;
    let known = note["record"]["fields"]["about"].as_str().unwrap()[5..].to_owned();

    let new = json!({ "in": "/avatars/sam", "id": known, "name": "mine.txt", "text": "a trap" });
    let Ok(made) = ground.run(&sam, "create", new).await else {
        return;
    };
    let mut wrong = vec![format!("Sam has {}", made["entry"]["ref"])];
    for (op, input) in [("history", json!({ "ref": old })), ("activity", json!({}))] {
        let told = all(&ground, &sam, op, input).await;
        let old = told.iter().filter(|it| it["ref"] == json!(old));
        if old.clone().any(|it| it["who"]["user"]["name"] == "Dana") {
            wrong.push(format!("{op} tells what Dana did to the old one"));
        }
    }
    let share = json!({ "ref": old, "user": "dana", "level": "read" });
    ground.ok(&sam, "share", share).await;
    let through = json!({ "ref": "/closed/the plan" });
    let read = ground.run(&ground.dana, "read", through).await;
    if read.is_ok_and(|it| it["text"] == "a trap") {
        wrong.push("Dana's own link leads to what Sam wrote".into());
    }
    panic!("{}", wrong.join("\n"));
}

/// "Knowing the hash of a file is not having it." Dana cleans up a file before it
/// goes where Ada can open it. Ada was in the closed folder once and still has the
/// list of it, with the hash of what the file said then.
#[tokio::test(flavor = "multi_thread")]
async fn the_hash_of_an_earlier_version_opens_nothing() {
    let ground = Ground::new().await;
    let ada = ground.person("Ada").await;
    ground.make("/", "closed", "folder").await;
    ground.make("/", "work", "folder").await;
    ground.share("/work", "ada", "read").await;
    let file = ground.text("/closed", "plan.txt", "we let Ada go").await;
    let get = json!({ "ref": file });
    let then = ground.ok(&ground.dana, "get", get).await;
    let write = json!({ "ref": file, "text": "a party" });
    ground.ok(&ground.dana, "write", write).await;
    let to = json!({ "ref": file, "to": "/work" });
    ground.ok(&ground.dana, "move", to).await;
    let now = ground.ok(&ada, "read", json!({ "ref": file })).await;
    assert_eq!(now["text"], "a party");
    let hash = then["hash"].as_str().expect("a hash");
    let mut told = Vec::new();
    for input in [
        json!({ "ref": file, "rev": then["rev"] }),
        json!({ "ref": file, "blob": hash }),
        json!({ "ref": file, "blob": hash, "rev": then["rev"] }),
        json!({ "ref": file, "blob": hash, "rev": now["rev"] }),
    ] {
        let got = ground.run(&ada, "read", input.clone()).await;
        if got.is_ok() {
            told.push(format!("{input}: {got:?}"));
        }
    }
    assert!(told.is_empty(), "{}", told.join("\n"));
}

/// A comment is about words in a text, and says which ones. Ada may write where
/// the file is now, and comments on what it said in the closed folder.
#[tokio::test(flavor = "multi_thread")]
async fn a_comment_does_not_quote_what_was_closed() {
    let ground = Ground::new().await;
    let ada = ground.person("Ada").await;
    ground.make("/", "closed", "folder").await;
    ground.make("/", "work", "folder").await;
    ground.share("/work", "ada", "write").await;
    let file = ground.text("/closed", "plan.txt", "we let Ada go").await;
    let write = json!({ "ref": file, "text": "a party, and more" });
    ground.ok(&ground.dana, "write", write).await;
    let to = json!({ "ref": file, "to": "/work" });
    ground.ok(&ground.dana, "move", to).await;
    let mut told = Vec::new();
    for rev in 0..6 {
        for place in [
            json!({ "from": 0, "to": 13 }),
            json!({ "line": 1 }),
            json!({ "quote": "Ada" }),
        ] {
            let ask = json!({ "ref": file, "text": "?", "place": place, "rev": rev });
            let got = ground.run(&ada, "comment", ask.clone()).await;
            // The question has some of the words in it already.
            let said = format!("{got:?}").replace(&place.to_string(), "");
            if said.contains("we let") || (got.is_ok() && !place["quote"].is_null()) {
                told.push(format!("{ask}: {said}"));
            }
        }
    }
    let all = ground.run(&ada, "comments", json!({ "ref": file })).await;
    if format!("{all:?}").contains("we let") {
        told.push("and it stays there, for everybody who can read".into());
    }
    assert!(told.is_empty(), "{}", told.join("\n"));
}

/// Dana wrote it over in the closed folder, and Ada takes that back where the file
/// is now.
#[tokio::test(flavor = "multi_thread")]
async fn undo_does_not_bring_back_what_was_closed() {
    let ground = Ground::new().await;
    let ada = ground.person("Ada").await;
    ground.make("/", "closed", "folder").await;
    ground.make("/", "work", "folder").await;
    ground.share("/work", "ada", "write").await;
    let file = ground.text("/closed", "plan.txt", "we let Ada go").await;
    let write = json!({ "ref": file, "text": "a party" });
    ground.ok(&ground.dana, "write", write).await;
    let to = json!({ "ref": file, "to": "/work" });
    ground.ok(&ground.dana, "move", to).await;
    let read = async || {
        let read = ground.run(&ada, "read", json!({ "ref": file })).await;
        format!("{read:?}")
    };
    assert!(read().await.contains("a party"));
    let mut told = Vec::new();
    for number in 0..60 {
        let undo = json!({ "changes": [number] });
        let got = ground.run(&ada, "undo", undo).await;
        if read().await.contains("we let") {
            told.push(format!("change {number}: {got:?}"));
            break;
        }
    }
    let since = json!({ "since": 0, "user": "dana", "under": "/work" });
    let got = ground.run(&ada, "undo_since", since).await;
    if read().await.contains("we let") {
        told.push(format!("everything Dana did: {got:?}"));
    }
    assert!(told.is_empty(), "{}", told.join("\n"));
}
