//! What everybody sees of everybody: pictures, a status, who wants quiet, who
//! can connect AIs to an avatar. And where somebody opened things.

use crate::stage::Stage;
use nbk_core::{Body, Caller, Core, Error, Event, Level, Op, op};
use nbk_driver::{Value, json};
use std::io::Read;

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n and the rest of it";
const DAY: i64 = 24 * 60 * 60 * 1000;

async fn upload(stage: &Stage, who: &Caller, bytes: &'static [u8]) -> String {
    let op = Op::parse("upload", json!({})).unwrap();
    assert_eq!(op.about().body, Body::BytesIn);
    let answer = stage.tree.send(who, op.into(), Box::new(bytes)).await;
    let answer = serde_json::to_value(answer.unwrap()).unwrap();
    answer["id"].as_str().unwrap().to_owned()
}

/// One user, as somebody sees them in the list.
async fn seen(stage: &Stage, who: &Caller, name: &str) -> Value {
    let users = stage.ok(who, "avatars", json!({ "text": name })).await;
    users["items"][0].clone()
}

async fn open(stage: &Stage, who: &Caller, read: Value) -> nbk_core::Result<(String, Vec<u8>)> {
    let Op::Read(read) = Op::parse("read", read).unwrap() else {
        unreachable!()
    };
    let (contents, mut bytes) = stage.tree.open(who, read).await?;
    let mut all = Vec::new();
    bytes.read_to_end(&mut all).unwrap();
    assert_eq!(contents.bytes, Some(all.len() as u64));
    Ok((contents.name, all))
}

#[tokio::test(flavor = "multi_thread")]
async fn everybody_sees_a_picture_and_nothing_else_in_the_folder() {
    let stage = Stage::new().await;
    let (sam, lee) = (stage.person("Sam").await, stage.person("Lee").await);
    let blob = upload(&stage, &sam, PNG).await;
    let set = json!({ "picture": blob });
    let user = stage.ok(&sam, "set_avatar", set.clone()).await;
    assert_eq!(user["picture"], blob.as_str());
    assert_eq!(seen(&stage, &lee, "sam").await["picture"], blob.as_str());

    // Lee cannot open Sam's folder, and gets the picture all the same.
    let at = "/avatars/sam";
    let read = open(&stage, &lee, json!({ "ref": at, "blob": blob })).await;
    assert_eq!(read, Ok(("sam.png".into(), PNG.to_vec())));
    let part = json!({ "ref": at, "blob": blob, "from": 1, "to": 4 });
    assert_eq!(open(&stage, &lee, part).await.unwrap().1, b"PNG");
    let no = Err(Error::NoAccess { needs: Level::Read });
    let other = upload(&stage, &sam, b"a secret").await;
    for closed in [
        json!({ "ref": at }),
        json!({ "ref": at, "blob": other }),
        json!({ "ref": "/avatars/sam/x", "blob": blob }),
    ] {
        assert_eq!(open(&stage, &lee, closed.clone()).await, no, "{closed}");
    }

    // Nobody else uploads for Sam, and it has to be a picture.
    let theirs = stage.run(&lee, "set_avatar", set).await;
    assert!(matches!(theirs, Err(Error::BadInput { .. })), "{theirs:?}");
    let page = upload(&stage, &sam, b"<svg onload='x()'>").await;
    let page = stage
        .run(&sam, "set_avatar", json!({ "picture": page }))
        .await;
    assert!(matches!(page, Err(Error::BadInput { .. })), "{page:?}");

    // It survives cleaning up and a new start, and is gone when it is taken away.
    let stage = stage.again();
    assert!(
        open(&stage, &lee, json!({ "ref": at, "blob": blob }))
            .await
            .is_ok()
    );
    let away = json!({ "picture": "" });
    let user = stage.ok(&sam, "set_avatar", away).await;
    assert_eq!(user["picture"], json!(null));
    assert_eq!(
        open(&stage, &lee, json!({ "ref": at, "blob": blob })).await,
        no
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_status_is_for_everybody_and_ends_by_itself() {
    let stage = Stage::new().await;
    let (sam, lee) = (stage.person("Sam").await, stage.person("Lee").await);
    let mut watching = stage
        .tree
        .watch(
            &lee,
            op::Watch {
                on: vec![],
                after: None,
            },
        )
        .await
        .unwrap();
    let until = stage.now() + 5000;
    let boat = json!({ "text": " On a boat ", "emoji": "⛵", "until": until });
    let user = stage.ok(&sam, "set_status", boat).await;
    let shown = json!({ "text": "On a boat", "emoji": "⛵", "until": until });
    assert_eq!(user["status"], shown);
    let heard = async { while watching.next().await != Some(Event::People) {} };
    let heard = tokio::time::timeout(std::time::Duration::from_secs(20), heard).await;
    assert!(heard.is_ok(), "nobody was told");
    drop(watching);

    let stage = stage.again();
    assert_eq!(seen(&stage, &lee, "sam").await["status"], shown);
    stage.wait(5000);
    assert_eq!(seen(&stage, &lee, "sam").await["status"], json!(null));

    stage
        .ok(&sam, "set_status", json!({ "text": "Back" }))
        .await;
    assert_eq!(seen(&stage, &lee, "sam").await["status"]["text"], "Back");
    stage.ok(&sam, "set_status", json!({})).await;
    assert_eq!(seen(&stage, &lee, "sam").await["status"], json!(null));
    for wrong in [
        json!({ "text": "x".repeat(101) }),
        json!({ "text": "two\nlines" }),
        json!({ "emoji": "a b" }),
        json!({ "text": "late", "until": stage.now() }),
    ] {
        let answer = stage.run(&sam, "set_status", wrong.clone()).await;
        assert!(matches!(answer, Err(Error::BadInput { .. })), "{wrong}");
    }
    // An AI that may only look, or only use one folder, speaks for nobody.
    let reads = stage.connected(&sam, None, "read", None).await;
    let small = stage
        .connected(&sam, None, "write", Some(&["/avatars/sam"]))
        .await;
    let until = stage.now() + DAY;
    for ai in [reads, small] {
        for (op, input) in [
            ("set_status", json!({ "text": "Hi" })),
            ("set_quiet", json!({ "until": until })),
        ] {
            let answer = stage.run(&ai, op, input).await;
            assert_eq!(
                answer,
                Err(Error::NoAccess {
                    needs: Level::Write
                }),
                "{op}"
            );
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_notice_in_quiet_hours_arrives_and_says_so() {
    let stage = Stage::new().await;
    let sam = stage.person("Sam").await;
    stage.make("/", "work", "folder").await;
    let tell = async || {
        for level in ["read", "write"] {
            stage.share("/work", "sam", level).await;
        }
        let take = json!({ "ref": "/work", "user": "sam" });
        stage.ok(&stage.dana, "unshare", take).await;
        let notices = stage.ok(&sam, "notices", json!({ "unseen": true })).await;
        stage.ok(&sam, "see_notices", json!({})).await;
        notices["items"][0]["quiet"].as_bool().unwrap()
    };
    let quiet = async || {
        let user = seen(&stage, &stage.dana, "sam").await;
        // Whether, and never when.
        assert!(!user.to_string().contains("hours"), "{user}");
        user["quiet"].as_bool().unwrap()
    };
    assert!(!tell().await && !quiet().await);

    // The stage starts on a Thursday, at 16:00 in UTC. In Berlin it is 17:00.
    let hours = |from: u16, to: u16| json!([{ "days": ["thursday"], "from": from, "to": to }]);
    stage
        .ok(&sam, "set_avatar", json!({ "zone": "Europe/Berlin" }))
        .await;
    let here = 17 * 60;
    let set = json!({ "hours": hours(here - 5, here + 5) });
    let settings = stage.ok(&sam, "set_quiet", set).await;
    assert_eq!(settings["zone"], "Europe/Berlin");
    assert!(tell().await && quiet().await);
    stage.wait(6 * 60_000);
    assert!(!tell().await && !quiet().await);

    // By hand, next to the hours.
    let until = json!({ "hours": hours(here - 5, here + 5), "until": stage.now() + 60_000 });
    let settings = stage.ok(&sam, "set_quiet", until).await;
    assert_eq!(settings["hours"].as_array().unwrap().len(), 1);
    assert!(tell().await && quiet().await);
    let settings = stage.ok(&sam, "set_quiet", json!({})).await;
    assert_eq!(
        (&settings["hours"], &settings["until"]),
        (&json!([]), &json!(null))
    );
    assert!(!tell().await && !quiet().await);
    for wrong in [
        json!({ "hours": hours(1440, 0) }),
        json!({ "hours": [{ "days": [], "from": 0, "to": 5 }] }),
    ] {
        assert!(stage.run(&sam, "set_quiet", wrong).await.is_err());
    }
    let zone = stage
        .run(&sam, "set_avatar", json!({ "zone": "Moon" }))
        .await;
    assert!(matches!(zone, Err(Error::BadInput { .. })));
}

#[tokio::test(flavor = "multi_thread")]
async fn an_avatar_says_who_can_connect_to_it() {
    let stage = Stage::new().await;
    let sam = stage.person("Sam").await;
    stage.avatar("Bot").await;
    let connects = async |who: &Caller| {
        let bot = seen(&stage, who, "bot").await;
        let all = bot["connects"].as_array().unwrap().iter();
        let mut all: Vec<_> = all
            .map(|one| one["name"].as_str().unwrap().to_owned())
            .collect();
        all.sort();
        all
    };
    // Sam cannot open the page of the avatar, and has to know before sharing.
    assert_eq!(stage.level(&sam, "/avatars/bot").await, None);
    assert_eq!(connects(&sam).await, ["Dana"]);
    stage.share("/avatars/bot", "sam", "admin").await;
    assert_eq!(connects(&sam).await, ["Dana", "Sam"]);
    assert_eq!(seen(&stage, &sam, "dana").await["connects"], json!([]));
}

/// Opening things counts for every folder they are in, as far as whoever asks can
/// see.
#[tokio::test(flavor = "multi_thread")]
async fn the_map_counts_what_was_opened_where() {
    let stage = Stage::new().await;
    let sam = stage.person("Sam").await;
    let max = stage.person("Max").await;
    stage.share("/avatars", "max", "admin").await;
    stage.make("/", "work", "folder").await;
    stage.make("/work", "legal", "folder").await;
    stage.make("/work", "plan.txt", "text").await;
    stage.make("/work/legal", "deal.txt", "text").await;
    stage.share("/work", "sam", "read").await;
    let diary = json!({ "in": "/avatars/sam", "name": "diary.txt", "text": "x" });
    stage.ok(&sam, "create", diary).await;
    let ai = stage.connected(&sam, None, "read", None).await;
    let through = stage.ok(&sam, "connections", json!({})).await;
    let through = through[1]["id"].clone();
    let read = async |who: &Caller, at: &str, times: usize| {
        for _ in 0..times {
            stage.ok(who, "read", json!({ "ref": at })).await;
        }
    };
    read(&sam, "/work/plan.txt", 2).await;
    read(&sam, "/avatars/sam/diary.txt", 4).await;
    read(&ai, "/work/legal/deal.txt", 3).await;

    let map = async |who: &Caller, more: Value| {
        let mut ask = json!({ "user": "sam" });
        ask.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        let all = stage.ok(who, "opened_in", ask).await;
        let all = all.as_array().unwrap().iter();
        let mut all: Vec<_> = all
            .map(|one| {
                format!(
                    "{} {}",
                    one["folder"]["name"].as_str().unwrap(),
                    one["times"]
                )
            })
            .collect();
        all.sort();
        all
    };
    assert_eq!(
        map(&sam, json!({})).await,
        [
            "deal.txt 3",
            "diary.txt 4",
            "legal 3",
            "plan.txt 2",
            "sam 4",
            "work 5"
        ]
    );
    assert_eq!(
        map(&sam, json!({ "through": through })).await,
        ["deal.txt 3", "legal 3", "work 3"]
    );
    // An AI that was given one folder hears of nothing else, and not of what that
    // folder is in.
    let only: &[&str] = &["/work/legal"];
    let narrow = stage.connected(&sam, None, "read", Some(only)).await;
    assert_eq!(map(&narrow, json!({})).await, ["deal.txt 3", "legal 3"]);
    // Max looks after the accounts, and can open nothing of this.
    assert_eq!(map(&max, json!({})).await, [""; 0]);
    // Dana runs everything, and still sees nothing of Sam's own folder.
    let limit = json!({ "ref": "/work/legal", "on": true });
    stage.ok(&stage.dana, "limit", limit).await;
    let seen = map(&stage.dana, json!({})).await;
    assert_eq!(
        seen,
        [
            "Tidewater 5",
            "deal.txt 3",
            "legal 3",
            "plan.txt 2",
            "work 5"
        ]
    );
    assert_eq!(
        map(&sam, json!({ "since": stage.now() + DAY })).await,
        [""; 0]
    );
    let lee = stage.person("Lee").await;
    let no = stage.run(&lee, "opened_in", json!({ "user": "sam" })).await;
    assert_eq!(
        no,
        Err(Error::NoAccess {
            needs: Level::Admin
        })
    );
}
