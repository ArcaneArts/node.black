//! Access that ended, and whoever does not want that.

use crate::ground::{Ground, NO_WRITE, come_in};
use nbk_core::{Accounts, Caller, Core, Error, Op};
use nbk_driver::{Value, json};
use std::io::{self, Read};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

/// Bytes that arrive when a test says so.
struct Slowly {
    more: Receiver<Vec<u8>>,
    arrived: tokio::sync::mpsc::UnboundedSender<()>,
}

impl Read for Slowly {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        let _ = self.arrived.send(());
        // Nobody will send more, so this is the end.
        let bytes = self.more.recv().unwrap_or_default();
        into[..bytes.len()].copy_from_slice(&bytes);
        Ok(bytes.len())
    }
}

/// Starts sending a large file, loses access halfway, and goes on sending.
#[tokio::test(flavor = "multi_thread")]
async fn a_slow_upload_does_not_outlast_access() {
    let ground = Ground::new().await;
    let sam = ground.person("Sam").await;
    ground.make("/", "work", "folder").await;
    ground.text("/work", "old.txt", "as it was").await;
    let mut wrong = Vec::new();
    for (id, input) in [
        ("create", json!({ "in": "/work", "name": "new.txt" })),
        ("write", json!({ "ref": "/work/old.txt" })),
    ] {
        ground.share("/work", "sam", "write").await;
        let (send, more) = channel();
        let (arrived, mut started) = tokio::sync::mpsc::unbounded_channel();
        let bytes = Box::new(Slowly { more, arrived });
        let (tree, who) = (ground.tree.clone(), sam.clone());
        let op = Op::parse(id, input).unwrap();
        let sending = tokio::spawn(async move { tree.send(&who, op.into(), bytes).await });
        started.recv().await.unwrap();
        ground.unshare("/work", "sam").await;
        send.send(b"too late".to_vec()).unwrap();
        drop(send);
        let answer = sending.await.unwrap();
        if answer.is_ok() {
            wrong.push(id);
        }
    }
    assert!(
        wrong.is_empty(),
        "still worked after access ended: {wrong:?}"
    );
}

/// An action is on its way when Sam loses access, in each way there is. Whoever
/// took it away was told that it is done, so nothing of Sam's comes after that.
#[tokio::test(flavor = "multi_thread")]
async fn an_action_does_not_finish_after_access_ended() {
    let mut wrong = Vec::new();
    for how in [
        "unshare",
        "turned off",
        "cut off",
        "limited",
        "moved",
        "time",
    ] {
        let ground = Ground::new().await;
        let browser = ground.person("Sam").await;
        ground.make("/", "work", "folder").await;
        ground.make("/", "closed", "folder").await;
        let board = ground.make("/work", "board", "board").await;
        let end = (how == "time").then(|| ground.now() + 1000);
        let share = json!({ "ref": "/work", "user": "sam", "level": "write", "until": end });
        ground.ok(&ground.dana, "share", share).await;
        let new = json!({ "name": "x", "kind": "key", "level": "write" });
        let made = ground.ok(&browser, "connect", new).await;
        let key = made["key"].as_str().unwrap();
        let sam = ground.tree.enter(key, None).await.unwrap();

        let call = json!({ "ref": board, "action": "slowly", "input": { "title": "late" } });
        let (tree, who) = (ground.tree.clone(), sam.clone());
        let op = Op::parse("call", call).unwrap();
        let calling = tokio::spawn(async move { tree.run(&who, op.into()).await });
        ground.door.arrived.acquire().await.unwrap().forget();
        match how {
            "unshare" => ground.unshare("/work", "sam").await,
            "turned off" => {
                let off = json!({ "user": "sam", "on": false });
                ground.ok(&ground.dana, "turn_avatar", off).await;
            }
            "cut off" => {
                let off = json!({ "id": made["connection"]["id"], "on": false });
                ground.ok(&browser, "set_connection", off).await;
            }
            "limited" => {
                let limit = json!({ "ref": "/work", "on": true });
                ground.unshare("/work", "sam").await;
                ground.ok(&ground.dana, "limit", limit).await;
            }
            "moved" => {
                let away = json!({ "ref": board, "to": "/closed" });
                ground.ok(&ground.dana, "move", away).await;
            }
            _ => ground.wait(1000),
        }
        // It may be asked more than once, if it is tried again.
        ground.door.open.add_permits(5);
        let answer = calling.await.unwrap();
        let count = json!({ "ref": board, "query": { "kind": "note" } });
        let notes = ground.ok(&ground.dana, "tally", count).await[0]["count"].clone();
        if notes != 0 {
            wrong.push(format!("{how}: saved, and Sam heard {answer:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Somebody was invited, or lost every way in. Then their account was turned
/// off. The old link must not turn it on again.
#[tokio::test(flavor = "multi_thread")]
async fn an_old_invitation_does_not_turn_an_account_back_on() {
    let ground = Ground::new().await;
    let sam = ground.person("Sam").await;
    ground.make("/", "work", "folder").await;
    ground.share("/work", "sam", "write").await;
    ground.newcomer("Ivy").await;
    let mut back = Vec::new();
    for user in ["sam", "ivy"] {
        let code = ground.code(&ground.dana, user).await.unwrap();
        let off = json!({ "user": user, "on": false });
        ground.ok(&ground.dana, "turn_avatar", off).await;
        if ground
            .tree
            .accept(&code, nbk_core::WayIn::with_codes(vec!["kept".into()]))
            .await
            .is_ok()
        {
            back.push(user);
        }
    }
    let me = ground.run(&sam, "me", json!({})).await;
    assert!(back.is_empty(), "back in: {back:?}, and Sam gets {me:?}");
    assert_eq!(me, Err(Error::SignedOut));
}

/// "Acting as somebody ends when your own rights do." While Dana acts as Sam, they
/// make a key to Sam's account. Later Dana runs nothing any more.
#[tokio::test(flavor = "multi_thread")]
async fn acting_as_somebody_leaves_no_way_back_in() {
    let ground = Ground::new().await;
    ground.person("Sam").await;
    ground.person("Ada").await;
    ground.share("/", "ada", "admin").await;
    let as_sam = ground.dana_as("sam").await;
    let new = json!({ "name": "Sam's laptop", "kind": "device", "level": "admin" });
    let made = ground.connect(&as_sam, new).await;
    ground.unshare("/", "dana").await;
    assert!(ground.run(&as_sam, "me", json!({})).await.is_err());
    if let Ok((_, still)) = made {
        let me = ground.run(&still, "me", json!({})).await;
        let by = ground.run(&still, "connections", json!({})).await.unwrap();
        let made_by = &by[by.as_array().unwrap().len() - 1]["made_by"]["name"];
        panic!(
            "Dana is still {}, and Sam is told that {made_by} connected it",
            me.unwrap()["user"]["name"]
        );
    }
}

/// Whoever is Admin of an avatar can connect AIs to it, "and so can see what it
/// sees. The sharing dialog names them." Eve is not Admin any more, and nobody is
/// told that she still sees it.
#[tokio::test(flavor = "multi_thread")]
async fn whoever_loses_an_avatar_loses_what_it_sees() {
    let mut wrong = Vec::new();
    for how in ["unshare", "turned off"] {
        let ground = Ground::new().await;
        let eve = ground.person("Eve").await;
        ground.avatar("Claude").await;
        ground.make("/", "legal", "folder").await;
        ground.share("/legal", "claude", "read").await;
        ground.share("/avatars/claude", "eve", "admin").await;
        let new = json!({ "user": "claude", "name": "x", "kind": "ai", "level": "read" });
        let (_, ai) = ground.connect(&eve, new).await.unwrap();
        assert!(ground.level(&ai, "/legal").await.is_some());
        if how == "unshare" {
            ground.unshare("/avatars/claude", "eve").await;
        } else {
            let off = json!({ "user": "eve", "on": false });
            ground.ok(&ground.dana, "turn_avatar", off).await;
        }
        let legal = ground
            .ok(&ground.dana, "get_access", json!({ "ref": "/legal" }))
            .await;
        let users = legal["users"].as_array().unwrap();
        let claude = users.iter().find(|has| has["user"]["name"] == "Claude");
        let named = claude.unwrap()["connects"].to_string().contains("Eve");
        let still = matches!(
            ground.run(&ai, "get", json!({ "ref": "/legal" })).await,
            Ok(entry) if !entry["level"].is_null()
        );
        if still && !named {
            wrong.push(how);
        }
    }
    assert!(wrong.is_empty(), "Eve still sees it, unnamed: {wrong:?}");
}

/// "The last person who is Admin of everything cannot step down." Somebody who
/// never came does not count, or nobody could ever come in again.
#[tokio::test(flavor = "multi_thread")]
async fn somebody_who_never_came_is_not_the_last_admin() {
    let ground = Ground::new().await;
    ground.newcomer("Ada").await;
    ground.share("/", "ada", "admin").await;
    let away = json!({ "ref": "/", "user": "dana" });
    let off = json!({ "user": "dana", "on": false });
    let mut wrong = Vec::new();
    for (id, input) in [("unshare", away), ("turn_avatar", off)] {
        if ground.run(&ground.dana, id, input).await.is_ok() {
            wrong.push(id);
            break;
        }
    }
    assert!(
        wrong.is_empty(),
        "nobody is left who can come in: {wrong:?}"
    );
}

/// Does something over and over until it is told to stop.
fn keep_on(
    ground: &Arc<Ground>,
    who: &Caller,
    done: &Arc<AtomicBool>,
    id: &'static str,
    input: impl Fn(u64) -> Value + Send + 'static,
) -> tokio::task::JoinHandle<u64> {
    let (ground, who, done) = (ground.clone(), who.clone(), done.clone());
    tokio::spawn(async move {
        let mut worked = 0;
        for n in 0.. {
            if done.load(Ordering::SeqCst) {
                break;
            }
            worked += u64::from(ground.run(&who, id, input(n)).await.is_ok());
        }
        worked
    })
}

/// Sam has Write and hears that it will be taken away. A script renames the
/// folder without a pause, so that whoever wants to take it away is always too
/// late.
#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn nobody_can_hold_on_to_access_by_being_busy() {
    let ground = Arc::new(Ground::new().await);
    let sam = ground.person("Sam").await;
    let work = ground.make("/", "work", "folder").await;
    let home = ground
        .ok(&sam, "get", json!({ "ref": "/avatars/sam" }))
        .await;
    let home = home["ref"].clone();
    let done = Arc::new(AtomicBool::new(false));
    let mut busy = Vec::new();
    ground.share(&work, "sam", "write").await;
    for script in 0..4 {
        let work = work.clone();
        let rename = move |n| json!({ "ref": work, "name": format!("work {script} {n}") });
        busy.push(keep_on(&ground, &sam, &done, "move", rename));
        let home = home.clone();
        let handle = move |n| json!({ "user": home.as_str().unwrap()[5..], "handle": format!("sam-{script}-{n}") });
        busy.push(keep_on(&ground, &sam, &done, "set_avatar", handle));
    }
    let user = json!(sam.user);
    let mut failed = Vec::new();
    for round in 0..20 {
        tokio::time::sleep(Duration::from_millis(5)).await;
        let level = if round % 2 == 0 { "read" } else { "write" };
        let share = json!({ "ref": work, "user": user, "level": level });
        if let Err(e) = ground.run(&ground.dana, "share", share).await {
            failed.push(format!("share: {e}"));
        }
    }
    let off = json!({ "user": user, "on": false });
    if let Err(e) = ground.run(&ground.dana, "turn_avatar", off).await {
        failed.push(format!("turn_avatar: {e}"));
    }
    done.store(true, Ordering::SeqCst);
    for one in busy {
        one.await.unwrap();
    }
    assert!(failed.is_empty(), "{} failed: {failed:#?}", failed.len());
}

/// While Dana turns Sam off, Sam's scripts save other things about the same
/// account. None of them may write back an account that is on.
#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn being_turned_off_is_not_written_over() {
    let mut ground = Arc::new(Ground::new().await);
    let sam = ground.person("Sam").await;
    let user = json!(sam.user);
    let mut back = Vec::new();
    for round in 0..15 {
        let done = Arc::new(AtomicBool::new(false));
        let mut busy = Vec::new();
        let at = format!("node:{}", sam.user);
        for script in 0..3 {
            let at = at.clone();
            let own = move |_| json!({ "ref": at, "own": {} });
            busy.push(keep_on(&ground, &sam, &done, "set_settings", own));
            let user = user.clone();
            let handle =
                move |n| json!({ "user": user, "handle": format!("sam-{round}-{script}-{n}") });
            busy.push(keep_on(&ground, &sam, &done, "set_avatar", handle));
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
        let turn = |on: bool| json!({ "user": user, "on": on });
        while ground
            .run(&ground.dana, "turn_avatar", turn(false))
            .await
            .is_err()
        {}
        tokio::time::sleep(Duration::from_millis(20)).await;
        done.store(true, Ordering::SeqCst);
        for one in busy {
            one.await.unwrap();
        }
        if ground.run(&sam, "me", json!({})).await.is_ok() {
            back.push(format!("round {round}: on again"));
        }
        // What is in storage counts after the next start.
        let Ok(alone) = Arc::try_unwrap(ground) else {
            panic!("somebody still has it");
        };
        ground = Arc::new(alone.again());
        if ground.run(&sam, "me", json!({})).await.is_ok() {
            back.push(format!("round {round}: on again after a restart"));
        }
        while ground
            .run(&ground.dana, "turn_avatar", turn(true))
            .await
            .is_err()
        {}
        ground.run(&sam, "me", json!({})).await.unwrap();
    }
    assert!(back.is_empty(), "{}", back.join("\n"));
}

/// A client did not hear back and sends the same again. Whatever it is told then
/// has to be true.
#[tokio::test(flavor = "multi_thread")]
async fn sending_an_account_change_again_does_not_lie() {
    let ground = Ground::new().await;
    ground.person("Sam").await;
    let both = json!({ "user": "sam", "name": "Samuel", "handle": "samuel" });
    let set = ground
        .send(&ground.dana, "set_avatar", both, Some("1"))
        .await;
    assert_eq!(set.unwrap()["name"], "Samuel");

    ground.newcomer("Ivy").await;
    let invite = json!({ "user": "ivy" });
    let mut codes = Vec::new();
    for _ in 0..2 {
        let made = ground
            .send(&ground.dana, "invite", invite.clone(), Some("2"))
            .await;
        // An honest error would do.
        codes.extend(made.ok().map(|it| it["code"].as_str().unwrap().to_owned()));
    }
    let last = codes.last().unwrap();
    come_in(&ground.tree, last).await;

    let new = json!({ "name": "x", "kind": "key", "level": "read" });
    let mut keys = Vec::new();
    for _ in 0..2 {
        let made = ground
            .send(&ground.dana, "connect", new.clone(), Some("3"))
            .await;
        keys.extend(made.ok().map(|it| it["key"].as_str().unwrap().to_owned()));
    }
    let last = keys.last().unwrap();
    ground.tree.enter(last, None).await.unwrap();
}

/// A device was away while Sam went from Write to Read. What it has to say about
/// the board is refused, and nothing of it is saved.
#[tokio::test(flavor = "multi_thread")]
async fn a_device_that_was_away_has_only_what_is_allowed_now() {
    let ground = Ground::new().await;
    let sam = ground.person("Sam").await;
    let board = ground.make("/", "board", "board").await;
    ground.share(&board, "sam", "write").await;
    let add = json!({ "ref": board, "action": "add", "input": { "title": "a" } });
    let id = ground.ok(&ground.dana, "call", add).await["reply"].clone();
    ground.wait(30 * 24 * 60 * 60 * 1000);
    ground.share(&board, "sam", "read").await;
    let vote = |id: &str| json!({ "put": { "kind": "vote", "id": id, "fields": { "by": sam.user, "says": "yes" } } });
    let patch = json!({ "patch": { "kind": "note", "id": id, "fields": { "title": "b" } } });
    let draft = json!({ "put": { "kind": "draft", "id": "d", "fields": { "text": "x" } } });
    let merge = |changes: Value| json!({ "ref": board, "base": 0, "changes": changes });
    let mixed = merge(json!([vote("1"), draft, patch]));
    assert_eq!(ground.run(&sam, "merge", mixed).await, Err(NO_WRITE));
    let remove = json!([{ "remove": { "kind": "note", "id": id } }]);
    assert_eq!(
        ground.run(&sam, "merge", merge(remove)).await,
        Err(NO_WRITE)
    );
    for kind in ["vote", "draft"] {
        let count = json!({ "ref": board, "query": { "kind": kind } });
        let count = ground.ok(&sam, "tally", count).await;
        assert_eq!(count[0]["count"], 0, "half of it was saved");
    }
    // Sam's own is fine.
    ground.ok(&sam, "merge", merge(json!([vote("1")]))).await;
}
