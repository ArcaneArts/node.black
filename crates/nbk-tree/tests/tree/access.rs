//! Who can open what, at different depths and in every special case.

use crate::stage::Stage;
use nbk_core::{Caller, Core, Error, Level, Op};
use nbk_driver::json;
use std::sync::atomic::Ordering;

const ALL: [&str; 6] = [
    "/",
    "/work",
    "/work/plan.txt",
    "/work/legal",
    "/work/legal/deal.txt",
    "/work/legal/old",
];

async fn office() -> Stage {
    let stage = Stage::new().await;
    stage.make("/", "work", "folder").await;
    stage.make("/work", "plan.txt", "text").await;
    stage.make("/work", "legal", "folder").await;
    stage.make("/work/legal", "deal.txt", "text").await;
    stage.make("/work/legal", "old", "folder").await;
    stage
}

/// What somebody may do in each of [`ALL`], as one letter each.
async fn levels(stage: &Stage, who: &nbk_core::Caller) -> String {
    let mut out = String::new();
    for at in ALL {
        let level = stage.level(who, at).await;
        out.push(level.map_or('-', |level| level.chars().next().unwrap()));
    }
    out
}

#[tokio::test(flavor = "multi_thread")]
async fn sharing_reaches_as_far_as_it_says() {
    let stage = office().await;
    let sam = stage.person("Sam").await;
    assert_eq!(levels(&stage, &sam).await, "------");

    stage.share("/work", "sam", "read").await;
    assert_eq!(levels(&stage, &sam).await, "-rrrrr");
    stage.share("/work/legal", "sam", "write").await;
    assert_eq!(levels(&stage, &sam).await, "-rrwww");
    // Giving less further down takes nothing away.
    stage.share("/work", "sam", "admin").await;
    stage.share("/work/legal", "sam", "read").await;
    assert_eq!(levels(&stage, &sam).await, "-aaaaa");

    for at in ["/work", "/work/legal"] {
        let take = json!({ "ref": at, "user": "sam" });
        stage.ok(&stage.dana, "unshare", take).await;
    }
    assert_eq!(levels(&stage, &sam).await, "------");

    let only = json!({ "ref": "/work", "user": "sam", "level": "write", "only_here": true });
    stage.ok(&stage.dana, "share", only).await;
    assert_eq!(levels(&stage, &sam).await, "-ww---");
    assert_eq!(
        stage.names(&sam, "/work").await,
        ["legal (closed)", "plan.txt"]
    );

    let until =
        json!({ "ref": "/work", "user": "sam", "level": "read", "until": stage.now() + 1000 });
    stage.ok(&stage.dana, "share", until).await;
    assert_eq!(levels(&stage, &sam).await, "-rrrrr");
    stage.wait(1000);
    assert_eq!(levels(&stage, &sam).await, "------");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_limited_folder_lets_only_admins_in_from_above() {
    let stage = office().await;
    let (sam, ada) = (stage.person("Sam").await, stage.person("Ada").await);
    stage.share("/work", "sam", "write").await;
    stage.share("/work", "ada", "admin").await;
    let limit = |on| json!({ "ref": "/work/legal", "on": on });
    let access = stage.ok(&ada, "limit", limit(true)).await;
    assert_eq!(access["kept_out"][0]["user"]["name"], "Sam");
    assert_eq!(levels(&stage, &sam).await, "-ww---");
    assert_eq!(levels(&stage, &ada).await, "-aaaaa");
    assert_eq!(
        stage.names(&sam, "/work").await,
        ["legal (closed)", "plan.txt"]
    );

    stage.share("/work/legal", "sam", "read").await;
    assert_eq!(levels(&stage, &sam).await, "-wwrrr");
    stage.ok(&ada, "limit", limit(false)).await;
    assert_eq!(levels(&stage, &sam).await, "-wwwww");
}

#[tokio::test(flavor = "multi_thread")]
async fn personal_folders_are_personal() {
    let stage = office().await;
    let sam = stage.person("Sam").await;
    let new = json!({ "in": "/avatars/sam", "name": "diary.txt", "text": "Dear diary" });
    stage.ok(&sam, "create", new).await;
    assert_eq!(
        stage.level(&sam, "/avatars/sam/diary.txt").await.as_deref(),
        Some("admin")
    );
    // Dana runs the whole organization, and still cannot look.
    assert_eq!(stage.level(&stage.dana, "/avatars/sam").await, None);
    assert_eq!(
        stage.level(&stage.dana, "/avatars/sam/diary.txt").await,
        None
    );
    assert_eq!(
        stage.names(&stage.dana, "/avatars").await,
        ["dana", "sam (closed)"]
    );
    // Sam decides.
    let share = json!({ "ref": "/avatars/sam", "user": "dana", "level": "read" });
    stage.ok(&sam, "share", share).await;
    assert_eq!(
        stage
            .level(&stage.dana, "/avatars/sam/diary.txt")
            .await
            .as_deref(),
        Some("read")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn names_above_are_not_told() {
    let stage = office().await;
    let sam = stage.person("Sam").await;
    stage.share("/work/legal/old", "sam", "read").await;
    let entry = stage
        .ok(&sam, "get", json!({ "ref": "/work/legal/old" }))
        .await;
    assert_eq!(entry["above"], json!([]));
    stage.share("/work/legal", "sam", "read").await;
    let entry = stage
        .ok(&sam, "get", json!({ "ref": "/work/legal/old" }))
        .await;
    assert_eq!(entry["above"][0]["name"], "legal");
    assert_eq!(entry["above"].as_array().unwrap().len(), 1);

    let access = stage
        .ok(&sam, "get_access", json!({ "ref": "/work/legal/old" }))
        .await;
    let users = access["users"].as_array().unwrap();
    let dana = users
        .iter()
        .find(|has| has["user"]["name"] == "Dana")
        .unwrap();
    assert_eq!(
        dana["above"]["from"],
        json!(null),
        "it told where Dana has it from"
    );
}

/// Whether something is there must not make a difference to somebody who cannot
/// look.
#[tokio::test(flavor = "multi_thread")]
async fn a_path_does_not_tell_what_is_there() {
    let stage = office().await;
    let sam = stage.person("Sam").await;
    let no = Err(Error::NoAccess { needs: Level::Read });
    for at in [
        "/work",
        "/nothing",
        "/work/legal",
        "/work/nothing",
        "/work/plan.txt/x",
    ] {
        assert_eq!(
            stage.run(&sam, "get", json!({ "ref": at })).await,
            no,
            "{at}"
        );
    }
    stage.share("/work", "sam", "read").await;
    let missing = stage
        .run(&sam, "get", json!({ "ref": "/work/nothing" }))
        .await;
    assert_eq!(missing, Err(Error::not_found("/work/nothing")));
}

#[tokio::test(flavor = "multi_thread")]
async fn what_a_link_leads_to_decides() {
    let stage = office().await;
    let sam = stage.person("Sam").await;
    stage.make("/", "shared", "folder").await;
    stage.share("/shared", "sam", "admin").await;
    let link = json!({ "in": "/shared", "to": "/work/legal", "name": "contracts" });
    stage.ok(&stage.dana, "link", link).await;

    assert_eq!(
        stage.level(&sam, "/shared/contracts").await.as_deref(),
        Some("admin")
    );
    let no = Err(Error::NoAccess { needs: Level::Read });
    for at in ["/shared/contracts", "/shared/contracts/deal.txt"] {
        let list = stage.run(&sam, "get_status", json!({ "ref": at })).await;
        assert_eq!(list, no, "{at}");
    }
    let names = stage.names(&stage.dana, "/shared/contracts").await;
    assert_eq!(names, ["deal.txt", "old"]);
    // Nobody links to what they cannot open.
    let link = json!({ "in": "/shared", "to": "/work/plan.txt" });
    assert_eq!(stage.run(&sam, "link", link).await, no);

    // Two links that lead to each other end in an error, and not never.
    let a = stage.ok(
        &stage.dana,
        "link",
        json!({ "in": "/shared", "to": "/shared", "name": "a" }),
    );
    a.await;
    let deep = format!("/shared{}", "/a".repeat(40));
    stage.names(&stage.dana, &deep).await;
}

/// With Write you can move a folder. That must not open what somebody limited
/// inside it, neither to you nor to anybody else.
#[tokio::test(flavor = "multi_thread")]
async fn moving_a_folder_opens_nothing_limited_in_it() {
    let stage = office().await;
    let sam = stage.person("Sam").await;
    stage.share("/work", "sam", "write").await;
    let limit = json!({ "ref": "/work/legal", "on": true });
    stage.ok(&stage.dana, "limit", limit).await;

    let steal = json!({ "ref": "/work", "to": "/avatars/sam" });
    let refused = stage.run(&sam, "move", steal).await;
    assert!(matches!(refused, Err(Error::Refused { .. })), "{refused:?}");
    assert_eq!(stage.level(&sam, "/work/legal").await, None);
}

/// What somebody has comes from the folders above, and at home that is Admin. So
/// with Write nobody carries something home, and with Admin they do.
#[tokio::test(flavor = "multi_thread")]
async fn nobody_gets_more_by_moving() {
    let stage = office().await;
    let sam = stage.person("Sam").await;
    stage.share("/work", "sam", "write").await;
    let home = json!({ "ref": "/work/plan.txt", "to": "/avatars/sam" });
    let refused = stage.run(&sam, "move", home.clone()).await;
    assert!(matches!(refused, Err(Error::Refused { .. })), "{refused:?}");
    // Where they have the same, it can go.
    stage.make("/", "team", "folder").await;
    stage.share("/team", "sam", "write").await;
    let there = json!({ "ref": "/work/plan.txt", "to": "/team" });
    let moved = stage.ok(&sam, "move", there).await;
    // Not where they have it for longer.
    stage.make("/", "guests", "folder").await;
    let end = stage.now() + 1000;
    let soon = json!({ "ref": "/guests", "user": "sam", "level": "write", "until": end });
    stage.ok(&stage.dana, "share", soon).await;
    let guide = stage.make("/guests", "guide.txt", "text").await;
    let keep = json!({ "ref": guide, "to": "/team" });
    let refused = stage.run(&sam, "move", keep).await;
    assert!(matches!(refused, Err(Error::Refused { .. })), "{refused:?}");

    let admin = json!({ "ref": moved["ref"], "user": "sam", "level": "admin" });
    stage.ok(&stage.dana, "share", admin).await;
    let home = json!({ "ref": moved["ref"], "to": "/avatars/sam" });
    stage.ok(&sam, "move", home).await;
}

/// Somebody puts something of their own in the wrong folder. Taking that back
/// gives them no more than they had.
#[tokio::test(flavor = "multi_thread")]
async fn ones_own_move_can_be_taken_back() {
    let stage = office().await;
    let sam = stage.person("Sam").await;
    stage.share("/work", "sam", "write").await;
    let new = json!({ "in": "/avatars/sam", "name": "mine.txt", "text": "x" });
    stage.ok(&sam, "create", new).await;
    let there = json!({ "ref": "/avatars/sam/mine.txt", "to": "/work" });
    let moved = stage.ok(&sam, "move", there).await;
    let home = json!({ "ref": moved["ref"], "to": "/avatars/sam" });
    let refused = stage.run(&sam, "move", home).await;
    assert!(matches!(refused, Err(Error::Refused { .. })), "{refused:?}");
    let last = json!({ "ref": moved["ref"], "limit": 1 });
    let last = stage.ok(&sam, "history", last).await["items"][0].clone();
    assert_eq!(last["what"], "place");
    let undo = json!({ "changes": [last["change"]] });
    let undone = stage.ok(&sam, "undo", undo).await;
    assert_eq!(undone["changes"], json!([last["change"]]), "{undone}");
    assert_eq!(stage.names(&sam, "/avatars/sam").await, ["mine.txt"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn moving_something_changes_who_can_open_it_at_once() {
    let stage = office().await;
    let (sam, lee) = (stage.person("Sam").await, stage.person("Lee").await);
    stage.make("/", "team", "folder").await;
    stage.share("/work", "sam", "read").await;
    stage.share("/team", "lee", "read").await;
    let deal = stage
        .ok(&sam, "get", json!({ "ref": "/work/legal/deal.txt" }))
        .await;
    let deal = deal["ref"].as_str().unwrap();
    assert_eq!(stage.level(&lee, deal).await, None);
    let to = json!({ "ref": "/work/legal", "to": "/team" });
    stage.ok(&stage.dana, "move", to).await;
    assert_eq!(stage.level(&sam, deal).await, None);
    assert_eq!(stage.level(&lee, deal).await.as_deref(), Some("read"));
}

#[tokio::test(flavor = "multi_thread")]
async fn there_is_always_an_admin() {
    let stage = office().await;
    let _ada = stage.person("Ada").await;
    let _bot = stage.avatar("Bot").await;
    let refused = |answer: &crate::stage::Result<_>| matches!(answer, Err(Error::Refused { .. }));
    let away = json!({ "ref": "/", "user": "dana" });
    let down = json!({ "ref": "/", "user": "dana", "level": "write" });
    let until = json!({ "ref": "/", "user": "dana", "level": "admin", "until": stage.now() + 9 });
    let off = json!({ "user": "dana", "on": false });
    // An avatar does not count. It cannot let anybody in again.
    stage.share("/", "bot", "admin").await;
    for (id, input) in [
        ("unshare", &away),
        ("share", &down),
        ("share", &until),
        ("turn_avatar", &off),
    ] {
        let answer = stage.run(&stage.dana, id, input.clone()).await;
        assert!(refused(&answer), "{id} {input}: {answer:?}");
    }
    let bot = json!({ "ref": "/avatars/bot", "user": "dana" });
    assert!(refused(&stage.run(&stage.dana, "unshare", bot).await));

    stage.share("/", "ada", "admin").await;
    // Both step down at the same moment, and one of them has to stay.
    let ada = json!({ "ref": "/", "user": "ada" });
    let (one, two) = tokio::join!(
        stage.run(&stage.dana, "unshare", away),
        stage.run(&stage.dana, "unshare", ada)
    );
    assert!(one.is_ok() != two.is_ok(), "{one:?} {two:?}");
}

/// Answers are kept in memory. While many people look, somebody shares and
/// unshares over and over. Whoever is told that it is done must find it done,
/// however many answers were being worked out at that moment.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn access_is_right_the_moment_it_changes() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    let stage = Arc::new(office().await);
    let sam = stage.person("Sam").await;
    let done = Arc::new(AtomicBool::new(false));
    let mut crowd = Vec::new();
    for _ in 0..6 {
        let (stage, sam, done) = (stage.clone(), sam.clone(), done.clone());
        crowd.push(tokio::spawn(async move {
            while !done.load(Ordering::SeqCst) {
                stage.level(&sam, "/work/legal/deal.txt").await;
            }
        }));
    }
    for round in 0..60 {
        stage.share("/work", "sam", "read").await;
        let level = stage.level(&sam, "/work/legal/deal.txt").await;
        assert_eq!(level.as_deref(), Some("read"), "round {round}");
        let take = json!({ "ref": "/work", "user": "sam" });
        stage.ok(&stage.dana, "unshare", take).await;
        let level = stage.level(&sam, "/work/legal/deal.txt").await;
        assert_eq!(level, None, "round {round}");
    }
    done.store(true, Ordering::SeqCst);
    for one in crowd {
        one.await.unwrap();
    }
}

/// The size of a folder must not tell how much is in what somebody cannot open.
#[tokio::test(flavor = "multi_thread")]
async fn a_total_does_not_tell_what_is_hidden() {
    let stage = office().await;
    let sam = stage.person("Sam").await;
    stage.share("/work", "sam", "read").await;
    let write = json!({ "ref": "/work/legal/deal.txt", "text": "x".repeat(1000) });
    stage.ok(&stage.dana, "write", write).await;
    let write = json!({ "ref": "/work/plan.txt", "text": "x".repeat(10) });
    stage.ok(&stage.dana, "write", write).await;
    let total = |who: nbk_core::Caller, at: &'static str| {
        let stage = &stage;
        async move { stage.ok(&who, "get", json!({ "ref": at })).await["total"].clone() }
    };
    assert_eq!(total(sam.clone(), "/work").await, 1010);
    let limit = json!({ "ref": "/work/legal", "on": true });
    stage.ok(&stage.dana, "limit", limit).await;
    assert_eq!(total(sam.clone(), "/work").await, json!(null));
    assert_eq!(total(sam, "/work/plan.txt").await, 10);
    assert_eq!(total(stage.dana.clone(), "/work").await, 1010);
    // Sam's own folder is closed to Dana, and it is in here.
    assert_eq!(total(stage.dana.clone(), "/").await, json!(null));

    // With "only this folder", what is in the folders in it does not count, and
    // is not told either. Once those are open, there is nothing to hide.
    let lee = stage.person("Lee").await;
    let only = json!({ "ref": "/work", "user": "lee", "level": "read", "only_here": true });
    stage.ok(&stage.dana, "share", only).await;
    assert_eq!(total(lee.clone(), "/work").await, json!(null));
    stage.share("/work/legal", "lee", "read").await;
    let inside = stage
        .ok(&stage.dana, "list", json!({ "ref": "/work" }))
        .await;
    for folder in inside["items"].as_array().unwrap() {
        if folder["kind"] == "folder" {
            stage
                .share(folder["ref"].as_str().unwrap(), "lee", "read")
                .await;
        }
    }
    assert_eq!(total(lee, "/work").await, 1010);
}

/// Somebody looks into a folder in the very moment in which something in it gets
/// limited. What they read before that is old by the time they have it. If it was
/// remembered, whatever is in there would stay open to everybody who could open it
/// before, although whoever limited it was told that it is done.
#[tokio::test(flavor = "multi_thread")]
async fn what_was_looked_up_before_a_change_is_not_remembered() {
    let stage = office().await;
    let sam = stage.person("Sam").await;
    stage.share("/", "sam", "read").await;
    let plan = stage.ok(&stage.dana, "get", json!({ "ref": "/work/plan.txt" }));
    let plan = plan.await["ref"].as_str().unwrap().to_owned();
    for (id, input) in [
        ("list", json!({ "ref": "/" })),
        ("get", json!({ "ref": "/work/plan.txt" })),
    ] {
        assert_eq!(stage.level(&sam, &plan).await.as_deref(), Some("read"));
        let (tree, dana) = (stage.tree.clone(), stage.dana.clone());
        let limit = Op::parse("limit", json!({ "ref": "/work", "on": true })).unwrap();
        let here = tokio::runtime::Handle::current();
        let hook = move || {
            let done = here.block_on(tree.run(&dana, limit.into()));
            done.unwrap_or_else(|e| panic!("{e}"));
        };
        stage.hooks.after_look.set(hook);
        stage.ok(&stage.dana, id, input).await;
        assert!(stage.hooks.after_look.is_done());
        assert_eq!(stage.level(&sam, &plan).await, None, "after {id}");
        let open = json!({ "ref": "/work", "on": false });
        stage.ok(&stage.dana, "limit", open).await;
    }
}

/// A list says what somebody may do with each thing in it, and for that it does
/// not ask storage about one after the other. With 50,000 files that is most of
/// the time it takes.
#[tokio::test(flavor = "multi_thread")]
async fn a_long_list_is_not_many_questions() {
    let stage = office().await;
    let sam = stage.person("Sam").await;
    stage.share("/work", "sam", "read").await;
    for n in 0..60 {
        let new = json!({ "in": "/work", "name": format!("{n:02}.txt"), "text": "x" });
        stage.ok(&stage.dana, "create", new).await;
    }
    stage.share("/work/07.txt", "sam", "write").await;
    stage.hooks.asked.store(0, Ordering::SeqCst);
    let list = stage.ok(&sam, "list", json!({ "ref": "/work" })).await;
    let asked = stage.hooks.asked.load(Ordering::SeqCst);
    assert!(asked < 20, "{asked} questions for one list");
    let items = list["items"].as_array().unwrap();
    assert_eq!(items.len(), 62);
    for item in items {
        let name = item["name"].as_str().unwrap();
        let level = if name == "07.txt" { "write" } else { "read" };
        assert_eq!(item["level"], level, "{name}");
        let is_new = name.len() == "07.txt".len();
        assert!(!is_new || item["hash"].is_string(), "{name}: {item}");
    }
}

/// What an account can open, for the page of that account. Each sees of it what
/// they could look up in the places themselves.
#[tokio::test(flavor = "multi_thread")]
async fn what_somebody_was_given_is_one_list() {
    let stage = Stage::new().await;
    let sam = stage.person("Sam").await;
    let lee = stage.person("Lee").await;
    for (above, name) in [
        ("/", "projects"),
        ("/projects", "a"),
        ("/projects/a", "deep"),
        ("/projects/a/deep", "down"),
        ("/", "money"),
        ("/", "old"),
    ] {
        stage.make(above, name, "folder").await;
    }
    stage.make("/money", "plan.txt", "text").await;
    let given = async |who: &Caller, user: Option<&str>| -> Vec<String> {
        let all = stage.ok(who, "given", json!({ "user": user })).await;
        let all = all["items"].as_array().unwrap().iter();
        all.map(|one| {
            let (name, share) = (one["entry"]["name"].as_str().unwrap(), &one["share"]);
            format!("{name} {}", share["level"].as_str().unwrap())
        })
        .collect()
    };
    assert_eq!(given(&sam, None).await, [""; 0]);
    stage.share("/projects", "sam", "read").await;
    // However deep, and also a single file.
    stage.share("/projects/a/deep/down", "sam", "write").await;
    stage.share("/money/plan.txt", "sam", "read").await;
    stage.share("/old", "sam", "write").await;
    let all = ["plan.txt read", "old write", "projects read", "down write"];
    let mut own = given(&sam, None).await;
    let mut dana = given(&stage.dana, Some("sam")).await;
    // A place comes before what is in it.
    let at = |name: &str| dana.iter().position(|one| one == name).unwrap();
    assert!(at("projects read") < at("down write"), "{dana:?}");
    let mut all = all.map(str::to_owned);
    all.sort();
    own.sort();
    dana.sort();
    assert_eq!((&own[..], &dana[..]), (&all[..], &all[..]));

    // Lee sees what both can open, and no name of anything else.
    assert_eq!(given(&lee, Some("sam")).await, [""; 0]);
    stage.share("/projects/a", "lee", "read").await;
    assert_eq!(given(&lee, Some("sam")).await, ["down write"]);

    // What is over, taken back or thrown away is not in it.
    let until = stage.now() + 1000;
    let share = json!({ "ref": "/old", "user": "sam", "level": "write", "until": until });
    stage.ok(&stage.dana, "share", share).await;
    stage.wait(2000);
    let trash = json!({ "ref": "/money/plan.txt" });
    stage.ok(&stage.dana, "trash", trash).await;
    assert_eq!(given(&sam, None).await, ["projects read", "down write"]);
    let take = json!({ "ref": "/projects", "user": "sam" });
    stage.ok(&stage.dana, "unshare", take).await;
    assert_eq!(given(&sam, None).await, ["down write"]);
}
