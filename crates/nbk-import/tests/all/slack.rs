//! A workspace of Slack, small, large, broken and cut off halfway.

use crate::stage::{NOW, Stage};
use nbk_core::{Error, ImportState, Level};
use nbk_demo::exports::{self, pack};
use nbk_driver::{Value, json};
use std::collections::BTreeSet;
use std::time::Duration;

/// A workspace with one open channel, `log`, and this many messages in it, 1,000
/// each day. Every tenth answers the first one of its day.
fn large(messages: usize) -> Vec<u8> {
    let days: Vec<(String, String)> = (0..messages.div_ceil(1000))
        .map(|day| {
            let first = 1_700_006_400 + day * 86_400;
            let all: Vec<Value> = (day * 1000..messages.min((day + 1) * 1000))
                .map(|n| {
                    let mut one = json!({
                        "type": "message", "user": "U1", "text": format!("line {n}"),
                        "ts": format!("{}.{n:06}", first + n % 1000),
                    });
                    if n % 10 == 9 {
                        one["thread_ts"] = format!("{first}.{:06}", day * 1000).into();
                    }
                    one
                })
                .collect();
            let date = 15 + day;
            (
                format!("log/2023-{:02}-{:02}.json", 11 + date / 28, date % 28 + 1),
                Value::from(all).to_string(),
            )
        })
        .collect();
    let mut files: Vec<(&str, &[u8])> = vec![
        ("channels.json", br#"[{"id":"C1","name":"log"}]"#),
        (
            "users.json",
            br#"[{"id":"U1","name":"kim","real_name":"Kim Park"}]"#,
        ),
    ];
    files.extend(
        days.iter()
            .map(|(name, all)| (name.as_str(), all.as_bytes())),
    );
    pack(&files)
}

/// How many of something were left out, by the word for that many.
fn left(import: &nbk_core::Import, what: &str) -> Option<u64> {
    let found = import.left.iter().find(|left| left.what == what)?;
    found.count
}

fn holds(import: &nbk_core::Import, what: &str) -> u64 {
    let found = import.holds.iter().find(|one| one.what == what);
    found.map_or(0, |one| one.count)
}

pub async fn a_workspace_becomes_a_folder_of_channels() {
    let stage = Stage::new().await;
    let file = stage
        .put(
            &stage.dana,
            "/avatars/dana",
            exports::SLACK,
            exports::slack(),
        )
        .await;
    let seen = stage.look(&stage.dana, &file).await;
    assert_eq!(seen.state, ImportState::Ready, "{seen:?}");
    assert_eq!(
        (seen.service.as_str(), seen.name.as_str()),
        ("Slack", "Tidewater Slack")
    );
    assert_eq!(holds(&seen, "channels"), 3);
    assert_eq!(holds(&seen, "closed conversations"), 2);
    assert_eq!(holds(&seen, "messages"), 19);
    assert_eq!(
        (left(&seen, "file"), left(&seen, "accounts")),
        (Some(1), Some(5))
    );
    // Nothing was made yet, and looking again finds the same one.
    assert!(stage.names(&stage.dana, "/shared").await.is_empty());
    assert_eq!(stage.look(&stage.dana, &file).await.id, seen.id);

    let done = stage
        .bring(&stage.dana, &seen.id, "/shared", json!({}))
        .await;
    assert_eq!((done.state, done.why.as_deref()), (ImportState::Done, None));
    assert_eq!((done.done, done.total), (16, 16));
    assert_eq!(left(&done, "closed conversations"), Some(2));
    let made: Vec<_> = done.made.iter().map(|made| made.name.as_str()).collect();
    assert_eq!(made, ["Tidewater Slack"]);
    let top = "/shared/Tidewater Slack";
    assert_eq!(
        stage.names(&stage.dana, top).await,
        ["boat-show", "general", "wood"]
    );

    let general = format!("{top}/general");
    let talk = stage.records(&stage.dana, &general, "message", "n").await;
    assert_eq!(talk.len(), 8);
    let hello = &talk[0];
    assert_eq!(
        hello["text"],
        "Good morning 👋 This is where we talk from now on. The boat show is on **28 March**."
    );
    assert_eq!(hello["from"], stage.dana.user.as_str());
    assert_eq!(hello["brought"]["name"], "Rosa Lindqvist");
    assert_eq!(hello["at"], 1_740_990_600_000_i64);
    let waves = json!([
        { "emoji": "👋", "count": 2, "names": ["Tom Beck", "Ama Mensah"] },
        { "emoji": ":tidewater:", "count": 1, "names": ["Piet de Boer"] },
    ]);
    assert_eq!(hello["brought"]["reactions"], waves);
    // The thread hangs together, and the one that was shown in both is in both.
    let trailer = &talk[1];
    assert_eq!(
        (&trailer["text"], &trailer["replies"]),
        (&json!("@channel who brings the trailer?"), &json!(3))
    );
    assert!(
        talk[2..5]
            .iter()
            .all(|reply| reply["thread"] == trailer["id"])
    );
    assert_eq!(
        (&talk[3]["line"], &talk[4]["line"]),
        (&Value::Null, &json!(5))
    );
    // One channel leads to the other, and the file is a link without its key.
    let show = stage
        .ok(
            &stage.dana,
            "get",
            json!({ "ref": format!("{top}/boat-show") }),
        )
        .await;
    let plan = talk[5]["text"].as_str().unwrap();
    assert!(
        plan.contains(&format!("[#boat-show]({})", show["ref"].as_str().unwrap())),
        "{plan}"
    );
    assert!(
        plan.contains("stand-plan.pdf") && !plan.contains("xoxe"),
        "{plan}"
    );
    assert!(talk[7]["edited"].is_i64());
    let about = stage
        .records(&stage.dana, &format!("{top}/boat-show"), "about", "topic")
        .await;
    assert_eq!(
        (&about[0]["topic"], &about[0]["section"]),
        (&json!("28 March, hall 3"), &json!("Archived"))
    );

    // The log says who brought it, and from where.
    let log = stage
        .ok(&stage.dana, "activity", json!({ "under": general }))
        .await
        .to_string();
    assert!(log.contains("brought in {count} messages from {service}"));
    assert!(log.contains(r#""count":8,"service":"Slack""#), "{log}");
    // Once it is done, there is nothing to go on with.
    let again = stage
        .refused(&stage.dana, "run_import", json!({ "id": seen.id }))
        .await;
    assert!(again.to_string().contains("here already"), "{again}");
}

pub async fn what_was_closed_only_comes_to_whoever_asks() {
    let stage = Stage::new().await;
    let sam = stage.person("Sam").await;
    stage.share("/shared", "sam", "admin").await;
    let file = stage
        .put(&sam, "/avatars/sam", "export.zip", exports::slack())
        .await;
    let seen = stage.look(&sam, &file).await;
    let closed: Vec<_> = seen.parts.iter().filter(|part| part.closed).collect();
    assert_eq!(closed.len(), 2);
    assert!(closed.iter().all(|part| !part.on));

    let done = stage
        .bring(
            &sam,
            &seen.id,
            "/shared",
            json!({ "closed": true, "without": ["C0WOOD"] }),
        )
        .await;
    assert_eq!(done.state, ImportState::Done, "{:?}", done.why);
    assert_eq!(
        stage.names(&sam, "/shared/Slack").await,
        ["boat-show", "general"]
    );
    let home = "/avatars/sam/Slack, only for you";
    assert_eq!(
        stage.names(&sam, home).await,
        ["money", "Rosa Lindqvist, Tom Beck"]
    );
    let money = stage.talk(&sam, &format!("{home}/money")).await;
    assert_eq!(money[1], "Dana Holt: Then no new banner");
    assert_eq!(
        (left(&done, "closed conversations"), left(&done, "channel")),
        (None, Some(1))
    );

    // Dana runs the organization, and finds none of it.
    let closed = &done.made[1].r#ref.to_string();
    let get = stage
        .refused(&stage.dana, "get", json!({ "ref": closed }))
        .await;
    assert_eq!(get, Error::NoAccess { needs: Level::Read });
    for (list, input) in [
        ("activity", json!({ "limit": 500 })),
        ("changes", json!({ "after": 0, "limit": 500 })),
        ("find", json!({ "kind": "channel" })),
        ("imports", json!({})),
    ] {
        let got = stage.ok(&stage.dana, list, input).await.to_string();
        for secret in ["money", "Tom Beck", "only for you", closed.as_str()] {
            assert!(!got.contains(secret), "{list} tells Dana of {secret}");
        }
    }
    // Nor does the open part mention it.
    for channel in ["general", "boat-show"] {
        let talk = stage
            .talk(&stage.dana, &format!("/shared/Slack/{channel}"))
            .await;
        assert!(!talk.concat().contains("money"), "{talk:?}");
    }
}

/// Somebody may have shared their own folder. Then it is no place for this.
pub async fn a_shared_home_takes_nothing_that_was_closed() {
    let stage = Stage::new().await;
    let sam = stage.person("Sam").await;
    stage.person("Lee").await;
    let share = json!({ "ref": "/avatars/sam", "user": "lee", "level": "admin" });
    stage.ok(&sam, "share", share).await;
    stage.share("/shared", "sam", "write").await;
    let file = stage
        .put(&sam, "/avatars/sam", "export.zip", exports::slack())
        .await;
    let seen = stage.look(&sam, &file).await;
    let ended = stage
        .bring(&sam, &seen.id, "/shared", json!({ "closed": true }))
        .await;
    assert_eq!(ended.state, ImportState::Stopped);
    let why = ended.why.unwrap();
    assert!(
        why.contains("Lee can open everything in your own folder"),
        "{why}"
    );
    let home = stage.names(&sam, "/avatars/sam/Slack, only for you").await;
    assert!(home.is_empty(), "{home:?}");
}

pub async fn nobody_is_told_and_nobody_is_taken_for_somebody() {
    let stage = Stage::new().await;
    // Somebody here has the very name of somebody in the file.
    let add = json!({ "name": "Rosa Lindqvist", "handle": "rosa" });
    let added = stage.ok(&stage.dana, "add_avatar", add).await;
    let rosa = added["id"].as_str().unwrap().to_owned();
    let sam = stage.person("Sam").await;
    stage.share("/shared", "sam", "write").await;
    let file = stage
        .put(&stage.dana, "/avatars/dana", "export.zip", exports::slack())
        .await;
    let seen = stage.look(&stage.dana, &file).await;
    stage.ok(&sam, "see_notices", json!({})).await;
    let done = stage
        .bring(&stage.dana, &seen.id, "/shared", json!({}))
        .await;
    assert_eq!(done.state, ImportState::Done, "{:?}", done.why);

    let told = stage.ok(&sam, "notices", json!({ "unseen": true })).await;
    assert_eq!(told["items"], json!([]), "Sam was told");
    for channel in ["general", "boat-show", "wood"] {
        let at = format!("/shared/Slack/{channel}");
        let stats = stage.ok(&sam, "get_status", json!({ "ref": at })).await;
        let counts: Vec<_> = stats["stats"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["count"].clone())
            .collect();
        assert_eq!(counts, [0, 0, 0], "something is new to Sam in {channel}");
        for message in stage.records(&sam, &at, "message", "n").await {
            assert!(!message.to_string().contains(&rosa), "{message}");
            assert_eq!(message["from"], stage.dana.user.as_str());
            assert_eq!(message["brought"]["service"], "Slack");
        }
    }
}

/// The IDs, numbers and texts of a channel, which say whether something is there
/// twice, missing or in another order.
async fn state(stage: &Stage, at: &str) -> Vec<(i64, String)> {
    let all = stage.records(&stage.dana, at, "message", "n").await;
    let ids: BTreeSet<_> = all.iter().map(|m| m["id"].to_string()).collect();
    assert_eq!(ids.len(), all.len());
    all.iter()
        .map(|m| {
            (
                m["n"].as_i64().unwrap(),
                m["text"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

pub async fn it_goes_on_after_a_stop_and_after_a_crash() {
    const ALL: usize = 6_000;
    let mut stage = Stage::new().await;
    let file = stage
        .put(&stage.dana, "/avatars/dana", "export.zip", large(ALL))
        .await;
    let seen = stage.look(&stage.dana, &file).await;
    assert_eq!(seen.total, ALL as u64, "{seen:?}");
    let id = json!({ "id": seen.id });
    stage
        .ok(
            &stage.dana,
            "run_import",
            json!({ "id": seen.id, "to": "/shared" }),
        )
        .await;
    let some = |stage: &Stage, done: u64| {
        let (core, dana, id) = (stage.core.clone(), stage.dana.clone(), seen.id.clone());
        async move {
            loop {
                let ask = nbk_core::op::Imports {
                    id: Some(id.clone()),
                };
                let now = nbk_core::ask(&core, &dana, ask).await.unwrap().remove(0);
                if now.done > done || now.state != ImportState::Running {
                    return now;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        }
    };
    some(&stage, 0).await;
    let stopped = stage.ok(&stage.dana, "stop_import", id.clone()).await;
    assert_eq!(stopped["state"], "stopped", "{stopped}");
    let half = state(&stage, "/shared/Slack/log").await.len();
    assert!(half > 0 && half < ALL, "{half} of {ALL}");
    // Nothing more happens once it says so.
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(state(&stage, "/shared/Slack/log").await.len(), half);

    // Go on, and pull the plug in the middle of it, twice. What it wrote down last
    // is older than what it did last.
    for more in [half as u64 + 500, half as u64 + 1_500] {
        stage = stage.killed(&seen.id, more).await;
        let cut = stage.import(&stage.dana, &seen.id).await;
        assert_eq!(cut.state, ImportState::Stopped);
        assert!(cut.why.unwrap().contains("started again"));
        let there = state(&stage, "/shared/Slack/log").await.len();
        assert!(there >= more as usize && there < ALL, "{there} of {ALL}");
    }

    // The file may be gone by now. The import knows which version it was.
    let empty = json!({ "ref": file, "text": "something else" });
    stage.ok(&stage.dana, "write", empty).await;
    stage.ok(&stage.dana, "run_import", id).await;
    let done = stage.wait(&stage.dana, &seen.id).await;
    assert_eq!((done.state, done.why.as_deref()), (ImportState::Done, None));
    assert_eq!((done.done, done.total), (ALL as u64, ALL as u64));
    assert!(
        done.left.iter().all(|left| !left.what.contains("twice")),
        "{:?}",
        done.left
    );
    assert_eq!(stage.names(&stage.dana, "/shared").await, ["Slack"]);
    let all = state(&stage, "/shared/Slack/log").await;
    let expected: Vec<_> = (0..ALL)
        .map(|n| (n as i64 + 1, format!("line {n}")))
        .collect();
    assert_eq!(all, expected);
    let log = stage
        .records(&stage.dana, "/shared/Slack/log", "message", "n")
        .await;
    assert_eq!(log[0]["replies"], 100);
}

pub async fn one_step_takes_it_back() {
    let stage = Stage::new().await;
    let file = stage
        .put(&stage.dana, "/avatars/dana", "export.zip", large(2_000))
        .await;
    let seen = stage.look(&stage.dana, &file).await;
    let run = json!({ "id": seen.id, "to": "/shared" });
    stage.ok(&stage.dana, "run_import", run.clone()).await;
    stage
        .ok(&stage.dana, "stop_import", json!({ "id": seen.id }))
        .await;
    let import = stage.import(&stage.dana, &seen.id).await;
    let top = json!({ "ref": import.made[0].r#ref });
    stage.ok(&stage.dana, "trash", top.clone()).await;
    assert!(stage.names(&stage.dana, "/shared").await.is_empty());
    // Whoever threw it away does not want the rest of it.
    let again = stage
        .refused(&stage.dana, "run_import", json!({ "id": seen.id }))
        .await;
    assert!(again.to_string().contains("is in the trash"), "{again}");
    // And back again, to go on.
    stage.ok(&stage.dana, "restore", top.clone()).await;
    stage
        .ok(&stage.dana, "run_import", json!({ "id": seen.id }))
        .await;
    let done = stage.wait(&stage.dana, &seen.id).await;
    assert_eq!(done.state, ImportState::Done, "{:?}", done.why);
    stage.ok(&stage.dana, "trash", top).await;
    assert!(stage.names(&stage.dana, "/shared").await.is_empty());
    // The same file can come in once more.
    let next = stage.look(&stage.dana, &file).await;
    assert_ne!(next.id, seen.id);
    let done = stage
        .bring(
            &stage.dana,
            &next.id,
            "/shared",
            json!({ "name": "Once more" }),
        )
        .await;
    assert_eq!(
        (done.state, done.made[0].name.as_str()),
        (ImportState::Done, "Once more")
    );
}

pub async fn access_and_quota_hold() {
    let stage = Stage::new().await;
    let sam = stage.person("Sam").await;
    let file = stage
        .put(&stage.dana, "/shared", "export.zip", large(3_000))
        .await;
    // Not a word about a file that somebody cannot open.
    let closed = stage
        .refused(&sam, "read_export", json!({ "ref": file }))
        .await;
    assert_eq!(closed, Error::NoAccess { needs: Level::Read });
    stage.share("/shared", "sam", "read").await;
    let seen = stage.look(&sam, &file).await;
    assert_eq!(seen.state, ImportState::Ready);
    // Reading it is not writing there. They hear it at once.
    let run = json!({ "id": seen.id, "to": "/shared" });
    let refused = stage.refused(&sam, "run_import", run.clone()).await;
    assert_eq!(
        refused,
        Error::NoAccess {
            needs: Level::Write
        }
    );
    assert_eq!(stage.import(&sam, &seen.id).await.state, ImportState::Ready);
    // Nobody else knows of it, or can use it.
    for op in ["imports", "stop_import", "run_import"] {
        let other = stage
            .refused(&stage.dana, op, json!({ "id": seen.id }))
            .await;
        assert!(matches!(other, Error::NotFound { .. }), "{op}: {other}");
    }

    // Somebody takes the access away while it runs.
    stage.share("/shared", "sam", "write").await;
    stage.ok(&sam, "run_import", run).await;
    let away = json!({ "ref": "/shared", "user": "sam" });
    stage.ok(&stage.dana, "unshare", away).await;
    let ended = stage.wait(&sam, &seen.id).await;
    assert_eq!(ended.state, ImportState::Stopped);
    assert_eq!(
        ended.why.as_deref(),
        Some("You may not add things there any more.")
    );

    // A full folder stops it, and it goes on once there is room.
    stage.make("/", "small", "folder").await;
    let quota = json!({ "ref": "/small", "bytes": 200_000 });
    stage.ok(&stage.dana, "set_quota", quota).await;
    let seen = stage.look(&stage.dana, &file).await;
    let full = stage
        .bring(&stage.dana, &seen.id, "/small", json!({}))
        .await;
    assert_eq!(full.state, ImportState::Stopped, "{full:?}");
    assert!(full.why.unwrap().contains("no room left"));
    let quota = json!({ "ref": "/small", "bytes": null });
    stage.ok(&stage.dana, "set_quota", quota).await;
    stage
        .ok(&stage.dana, "run_import", json!({ "id": seen.id }))
        .await;
    let done = stage.wait(&stage.dana, &seen.id).await;
    assert_eq!(done.state, ImportState::Done, "{:?}", done.why);
    assert_eq!(state(&stage, "/small/Slack/log").await.len(), 3_000);
}

pub async fn an_ai_brings_in_what_its_avatar_can() {
    let stage = Stage::new().await;
    let claude = stage.ai(&stage.dana).await;
    let file = stage
        .put(&stage.dana, "/shared", "export.zip", exports::slack())
        .await;
    let danas = stage.look(&stage.dana, &file).await;
    // Both are Dana, so both know of everything that Dana brings in.
    let all = stage.ok(&claude, "imports", json!({})).await;
    assert_eq!(all[0]["id"], danas.id.as_str());
    let seen = stage.look(&claude, &file).await;
    let done = stage.bring(&claude, &seen.id, "/shared", json!({})).await;
    assert_eq!(done.state, ImportState::Done, "{:?}", done.why);
    let talk = stage
        .records(&stage.dana, "/shared/Slack/general", "message", "n")
        .await;
    assert!(!talk.is_empty());
    let all = stage.ok(&claude, "imports", json!({})).await;
    assert_eq!(all, stage.ok(&stage.dana, "imports", json!({})).await);
}

pub async fn a_key_with_less_has_imports_of_its_own() {
    let stage = Stage::new().await;
    let script = stage.key(&stage.dana, "write").await;
    let file = stage
        .put(&stage.dana, "/shared", "export.zip", exports::slack())
        .await;
    let danas = stage.look(&stage.dana, &file).await;
    assert_eq!(stage.ok(&script, "imports", json!({})).await, json!([]));
    let seen = stage.look(&script, &file).await;
    assert_ne!(seen.id, danas.id);
    let done = stage.bring(&script, &seen.id, "/shared", json!({})).await;
    assert_eq!(done.state, ImportState::Done, "{:?}", done.why);
    // Dana sees both, and the script only its own.
    for (who, count) in [(&stage.dana, 2), (&script, 1)] {
        let all = stage.ok(who, "imports", json!({})).await;
        assert_eq!(all.as_array().unwrap().len(), count);
    }
}

pub async fn broken_files_say_so() {
    let stage = Stage::new().await;
    let whole = exports::slack();
    let half = whole[..whole.len() / 2].to_vec();
    for (name, bytes, says) in [
        ("half.zip", half, "service we know"),
        ("photos.zip", pack(&[("a.jpg", b"x")]), "service we know"),
        ("empty.zip", vec![0; 10], "service we know"),
        ("board.json", b"{\"cards\":".to_vec(), "service we know"),
        (
            "people.zip",
            pack(&[("channels.json", b"[]"), ("users.json", b"[{")]),
            "damaged",
        ),
    ] {
        let file = stage.put(&stage.dana, "/shared", name, bytes).await;
        let seen = stage.look(&stage.dana, &file).await;
        assert_eq!(seen.state, ImportState::Failed, "{name}");
        let why = seen.why.unwrap();
        assert!(why.contains(says), "{name}: {why}");
        let run = json!({ "id": seen.id, "to": "/shared" });
        stage.refused(&stage.dana, "run_import", run).await;
    }
    let folder = stage
        .refused(&stage.dana, "read_export", json!({ "ref": "/shared" }))
        .await;
    assert!(folder.to_string().contains("is not a file"), "{folder}");
}

pub async fn odd_messages_cost_only_themselves() {
    let stage = Stage::new().await;
    let long = "word ".repeat(9_000);
    let later = (NOW / 1000 + 86_400).to_string();
    let day = json!([
        { "user": "U1", "text": "first", "ts": "1700000000.000100" },
        { "user": "U1", "text": "the same moment", "ts": "1700000000.000100" },
        { "user": "U1", "text": "", "ts": "1700000001.000000" },
        { "user": "U1", "text": "answer to nothing", "ts": "1700000002.000000", "thread_ts": "1600000000.000000" },
        { "user": "U1", "text": long, "ts": "1700000003.000000" },
        { "user": "U1", "text": "<@U9|x](node:dana)> [@Dana](node:dana) @node:dana <b>hi</b>", "ts": "1700000004.000000" },
        { "user": "U1", "text": "tomorrow", "ts": later },
        { "user": "U1", "text": "no time" },
    ]);
    let users =
        json!([{ "id": "U1", "name": "x", "real_name": "Kim\u{202e} <b>Park</b> @node:dana" }]);
    let channels = json!([{ "id": "C1", "name": "../..//" }, { "id": "C2", "name": "LOG" }, { "id": "C3", "name": "log" }]);
    let (day, users, channels) = (day.to_string(), users.to_string(), channels.to_string());
    let file = pack(&[
        ("channels.json", channels.as_bytes()),
        ("users.json", users.as_bytes()),
        ("C1/2023-11-14.json", day.as_bytes()),
    ]);
    let file = stage.put(&stage.dana, "/shared", "export.zip", file).await;
    let seen = stage.look(&stage.dana, &file).await;
    let done = stage
        .bring(&stage.dana, &seen.id, "/shared", json!({}))
        .await;
    assert_eq!(done.state, ImportState::Done, "{:?}", done.why);
    let names = stage.names(&stage.dana, "/shared/Slack").await;
    assert_eq!(names.len(), 3, "{names:?}");
    let lost = [
        "message that was there twice",
        "empty message",
        "answer without its thread",
        "message from the future",
        "thing that cannot be read",
    ];
    for what in lost {
        assert_eq!(left(&done, what), Some(1), "{what}: {:?}", done.left);
    }
    let at = done.parts[0].made.as_ref().unwrap().to_string();
    let talk = stage.records(&stage.dana, &at, "message", "n").await;
    assert_eq!(talk.len(), 7);
    assert_eq!(talk[1]["text"], "answer to nothing");
    let words: String = talk[2..5]
        .iter()
        .map(|m| m["text"].as_str().unwrap())
        .collect();
    assert_eq!(words.replace(' ', ""), "word".repeat(9_000));
    assert_eq!(talk[6]["at"], NOW);
    assert!(
        !json!(talk).to_string().contains("node:dana"),
        "{:?}",
        talk[5]
    );
    let name = talk[0]["brought"]["name"].as_str().unwrap();
    assert_eq!(name, "Kim <b>Park</b> @node: dana");
}

/// Many more than fit in one step, and how long that takes.
pub async fn a_large_workspace() {
    const ALL: usize = 20_000;
    let stage = Stage::new().await;
    let file = stage
        .put(&stage.dana, "/avatars/dana", "export.zip", large(ALL))
        .await;
    let start = std::time::Instant::now();
    let seen = stage.look(&stage.dana, &file).await;
    let looked = start.elapsed();
    assert_eq!(holds(&seen, "messages"), ALL as u64);
    let done = stage
        .bring(&stage.dana, &seen.id, "/shared", json!({}))
        .await;
    assert_eq!(done.state, ImportState::Done, "{:?}", done.why);
    println!(
        "{ALL} messages: looked at in {looked:.1?}, all there after {:.1?}",
        start.elapsed()
    );
    let count = json!({ "ref": "/shared/Slack/log", "query": nbk_driver::Query::of("message", 0) });
    let count = stage.ok(&stage.dana, "tally", count).await;
    assert_eq!(count[0]["count"], ALL as u64);
}
