//! Connected folders on the real core, from the door to the disk over there.

use crate::sea::{ALL, Sea, Shelf};
use crate::world::World;
use nbk_core::Error;
use nbk_driver::{Value, json};
use nbk_mount::stand_in::*;
use nbk_reach::{Limits, Reach, Roots};
use std::io::ErrorKind;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::{Duration, Instant};

const FILES: &[(&str, &str)] = &[
    ("notes.txt", "one two three"),
    ("work/plan.txt", "the plan"),
    ("private/pay.txt", "salaries"),
];

/// Whether a text is somewhere in these bytes.
fn has(all: &[u8], text: &str) -> bool {
    all.windows(text.len()).any(|some| some == text.as_bytes())
}

/// A day with a connected folder, on every kind of server.
#[tokio::test(flavor = "multi_thread")]
async fn a_day_with_each() {
    let all = ALL.map(|name| (name, tokio::spawn(a_day(name))));
    for (name, day) in all {
        assert!(day.await.is_ok(), "{name}");
    }
}

async fn a_day(name: &'static str) {
    let sea = Sea::new(name, FILES).await;
    let world = sea.world().await;
    let dana = &world.dana;
    let at = |path: &str| json!({ "ref": format!("/far/{path}") });
    assert_eq!(
        world.names(dana, "/far").await,
        ["notes.txt", "private", "work"]
    );
    assert_eq!(world.text("/far/work/plan.txt").await, "the plan");

    // Here, and then there.
    let write = json!({ "ref": "/far/work/plan.txt", "text": "a better plan" });
    world.ok("write", write).await;
    let new = json!({ "in": "/far/work", "name": "ü & 100%.txt", "text": "new" });
    world.ok("create", new).await;
    let new = json!({ "in": "/far", "name": "Photos", "kind": "folder" });
    world.ok("create", new).await;
    world
        .ok(
            "move",
            json!({ "ref": "/far/notes.txt", "name": "old notes.txt" }),
        )
        .await;
    world
        .ok(
            "move",
            json!({ "ref": "/far/old notes.txt", "to": "/far/Photos" }),
        )
        .await;
    world.ok("trash", json!({ "ref": "/far/private" })).await;
    world.carry().await;
    let files = [
        "Photos/old notes.txt: one two three",
        "work/plan.txt: a better plan",
        "work/ü & 100%.txt: new",
    ];
    assert_eq!(sea.files(), files);

    // There, and then here.
    sea.put("work/plan.txt", "their plan");
    sea.put("work/more/deep.txt", "deep");
    sea.remove("work/ü & 100%.txt");
    world.look().await;
    world.look().await;
    assert_eq!(world.names(dana, "/far/work").await, ["more", "plan.txt"]);
    assert_eq!(world.names(dana, "/far/work/more").await, ["deep.txt"]);
    assert_eq!(world.text("/far/work/plan.txt").await, "their plan");

    // Both. Nobody loses anything.
    sea.put("work/plan.txt", "theirs");
    let write = json!({ "ref": "/far/work/plan.txt", "text": "ours" });
    world.ok("write", write).await;
    world.carry().await;
    let files = sea.files();
    assert!(files.contains(&"work/plan.txt: theirs".into()), "{files:?}");
    assert!(
        files.contains(&"work/plan (from Dana).txt: ours".into()),
        "{files:?}"
    );

    // What was thrown away comes back.
    let trash = world.ok("list_trash", json!({ "under": "/far" })).await;
    let mut trash = trash["items"].as_array().unwrap().iter();
    let private = trash.find(|it| it["name"] == "private").unwrap();
    world.ok("restore", json!({ "ref": private["ref"] })).await;
    world.carry().await;
    assert!(sea.files().contains(&"private/pay.txt: salaries".into()));
    assert_eq!(
        world.ok("get", at("private/pay.txt")).await["away"]["waiting"],
        false
    );

    // The password is nowhere to be read.
    for id in ["get", "get_settings", "history", "get_status", "describe"] {
        let answer = world.ok(id, json!({ "ref": "/far" })).await.to_string();
        assert!(!answer.contains(PASSWORD), "{id}: {answer}");
    }
    assert!(!has(&world.saved(), PASSWORD));
    let trouble = world.trouble.lock().unwrap().clone();
    assert_eq!(trouble, [""; 0]);
}

/// A large file whose connection breaks on the way goes on from there.
#[tokio::test(flavor = "multi_thread")]
async fn a_large_file_survives_a_break() {
    for name in ["s3", "sftp", "ftps"] {
        let sea = Sea::new(name, FILES).await;
        let world = sea.world().await;
        world.names(&world.dana, "/far").await;
        // Seven bytes, over and over.
        let text = "harbor ".repeat((20 << 20) / 7);
        match &sea.shelf {
            Shelf::Bucket(bucket) => bucket.now().full_after = Some(1),
            Shelf::Disk(disk) => disk.now().breaks_after = Some(15 << 20),
        }
        let new = json!({ "in": "/far", "name": "large.txt", "text": text });
        world.ok("create", new).await;
        world.carry().await;
        let line = format!("large.txt: {} bytes", text.len());
        assert!(sea.files().contains(&line), "{name}: {:?}", sea.files());
        let came = match &sea.shelf {
            Shelf::Bucket(bucket) => bucket.now().came,
            Shelf::Disk(disk) => disk.now().came,
        };
        assert!(came < 24 << 20, "{name}: {came}");
    }
}

/// What does not work says why, and nothing is saved.
#[tokio::test(flavor = "multi_thread")]
async fn says_why_it_cannot_connect() {
    let why = async |world: &World, settings: &Value| {
        let e = world
            .connect(settings.clone())
            .await
            .unwrap_err()
            .to_string();
        assert!(!e.contains(PASSWORD) && !e.contains("wrong"), "{e}");
        e
    };
    for name in ["s3", "webdav", "sftp", "ftps", "ftp"] {
        let sea = Sea::new(name, FILES).await;
        let world = World::new(sea.roots.clone()).await;
        let mut wrong = sea.settings.clone();
        wrong["password"] = "wrong".into();
        let no = why(&world, &wrong).await;
        assert!(
            no.contains("password") || no.contains("secret"),
            "{name}: {no}"
        );
        let mut wrong = sea.settings.clone();
        wrong["folder"] = "nothing/here".into();
        let no = why(&world, &wrong).await;
        assert!(
            no.contains("not there") || no.contains("no bucket"),
            "{name}: {no}"
        );
        // Nobody allowed this computer.
        world.ok("allow_servers", json!({ "servers": [] })).await;
        let no = why(&world, &sea.settings).await;
        assert!(no.contains("private network"), "{name}: {no}");
        assert_eq!(world.names(&world.dana, "/").await, ["avatars"]);
        // Nobody is there.
        world
            .ok("allow_servers", json!({ "servers": ["127.0.0.1"] }))
            .await;
        let settings = sea.settings.clone();
        drop(sea);
        let no = why(&world, &settings).await;
        assert!(
            no.contains("reach") || no.contains("answer"),
            "{name}: {no}"
        );
    }
}

/// Everything is on the public internet, and in truth on this computer.
struct Far;

#[nbk_driver::async_trait]
impl nbk_reach::Names for Far {
    async fn find(&self, _: &str, _: u16) -> std::io::Result<Vec<IpAddr>> {
        Ok(vec![IpAddr::from([93, 184, 216, 34])])
    }
    fn door(&self, at: SocketAddr) -> SocketAddr {
        ([127, 0, 0, 1], at.port()).into()
    }
}

/// A connection without encryption stays in the networks that somebody allowed.
#[tokio::test(flavor = "multi_thread")]
async fn nothing_goes_over_the_internet_in_the_open() {
    for name in ["s3", "webdav", "ftp", "sftp"] {
        let sea = Sea::new(name, FILES).await;
        let world = World::with(Reach::new().names(Arc::new(Far))).await;
        let mut settings = sea.settings.clone();
        let far = settings["server"]
            .as_str()
            .unwrap()
            .replace("127.0.0.1", "harbor.test");
        settings["server"] = far.into();
        let connected = world.connect(settings).await;
        if name == "sftp" {
            connected.unwrap();
            continue;
        }
        let no = connected.unwrap_err().to_string();
        assert!(no.contains("encrypt"), "{name}: {no}");
        match &sea.shelf {
            Shelf::Bucket(bucket) => assert_eq!(bucket.now().asked, [""; 0]),
            Shelf::Disk(disk) => assert_eq!(disk.now().entered, 0),
        }
    }
}

/// Whoever stands in for the server after that gets nothing.
#[tokio::test(flavor = "multi_thread")]
async fn another_ssh_server_at_the_same_address_is_not_the_same() {
    let sea = Sea::new("sftp", FILES).await;
    let world = sea.world().await;
    let before = world.names(&world.dana, "/far").await;
    let settings = world.ok("get_settings", json!({ "ref": "/far" })).await;
    let key = settings["own"]["server_key"].as_str().unwrap();
    assert!(key.starts_with("SHA256:"), "{key}");
    let port: u16 = sea.settings["server"]
        .as_str()
        .unwrap()
        .rsplit_once(':')
        .unwrap()
        .1
        .parse()
        .unwrap();
    let sea_settings = sea.settings.clone();
    drop(sea);
    let other = Disk::new(&[("notes.txt", "from somebody else")]);
    // The first one lets go of its port a moment after it ended.
    let until = Instant::now() + Duration::from_secs(20);
    let _running = loop {
        match sftp_at(other.clone(), None, port).await {
            Err(e) if e.kind() == ErrorKind::AddrInUse && Instant::now() < until => {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            running => break running.unwrap(),
        }
    };
    world.look().await;
    assert_eq!(other.now().entered, 0);
    // What was known still is.
    assert_eq!(world.names(&world.dana, "/far").await, before);
    let status = world.ok("get_status", json!({ "ref": "/far" })).await;
    let why = status["health"].to_string();
    assert!(why.contains("another key than before"), "{why}");
    // The same if nobody allows that server any more.
    world.ok("allow_servers", json!({ "servers": [] })).await;
    world.look().await;
    let status = world.ok("get_status", json!({ "ref": "/far" })).await;
    let why = status["health"].to_string();
    assert!(why.contains("private network"), "{why}");
    world
        .ok("allow_servers", json!({ "servers": ["127.0.0.1"] }))
        .await;
    // Somebody set it up again, and an Admin says that this is fine.
    let mut own = sea_settings.clone();
    own["server_key"] = Value::Null;
    own.as_object_mut().unwrap().remove("password");
    world
        .ok("set_settings", json!({ "ref": "/far", "own": own }))
        .await;
    world.look().await;
    assert!(other.now().entered > 0);
}

/// A private key works as well as a password, and is hidden as well.
#[tokio::test(flavor = "multi_thread")]
async fn a_key_signs_in_too() {
    let key = new_key().unwrap();
    let disk = Disk::new(FILES);
    let (running, _) = sftp(disk.clone(), Some(&key)).await.unwrap();
    let world = World::new(Roots::System).await;
    let settings = json!({
        "way": "sftp", "server": running.address(), "user": USER, "key": key, "folder": "work",
    });
    world.connect(settings).await.unwrap();
    assert_eq!(world.names(&world.dana, "/far").await, ["plan.txt"]);
    let secret = key.lines().nth(1).unwrap();
    assert!(!has(&world.saved(), secret));
    let settings = world.ok("get_settings", json!({ "ref": "/far" })).await;
    assert!(!settings.to_string().contains(secret), "{settings}");
}

/// The bucket keeps what was there, so nothing has to be kept here.
#[tokio::test(flavor = "multi_thread")]
async fn a_bucket_with_versions_gives_back_an_older_one() {
    // Somebody turned that on after there were files in it.
    let bucket = Bucket::new(FILES);
    bucket.now().keeps = true;
    let running = s3(bucket.clone()).await.unwrap();
    let world = World::new(Roots::System).await;
    let settings = json!({
        "way": "s3", "server": format!("http://{}", running.address()), "folder": NAME,
        "user": USER, "password": PASSWORD, "keep": 0,
    });
    world.connect(settings).await.unwrap();
    let settings = world.ok("get_settings", json!({ "ref": "/far" })).await;
    // The region was found out, and nobody had to know it.
    assert_eq!(settings["own"]["region"], REGION);
    world.names(&world.dana, "/far").await;
    // Never read here, and written over.
    let write = json!({ "ref": "/far/notes.txt", "text": "four" });
    world.named("r1", "write", write).await;
    world.carry().await;
    assert_eq!(world.text("/far/notes.txt").await, "four");
    world.ok("undo", json!({ "requests": ["r1"] })).await;
    world.carry().await;
    assert_eq!(world.text("/far/notes.txt").await, "one two three");
    assert!(bucket.all().contains(&"notes.txt: one two three".into()));
    // Another one, never read here, goes to the trash and comes back.
    let trash = json!({ "ref": "/far/work/plan.txt" });
    world.named("r2", "trash", trash).await;
    world.carry().await;
    let has_plan = || bucket.all().iter().any(|one| one.starts_with("work/plan"));
    assert!(!has_plan());
    world.ok("undo", json!({ "requests": ["r2"] })).await;
    world.carry().await;
    assert!(has_plan(), "{:?}", bucket.all());
}

/// A limited folder is not there for others, however the server is asked.
#[tokio::test(flavor = "multi_thread")]
async fn a_limited_folder_in_a_bucket_is_not_there() {
    let sea = Sea::new("s3", FILES).await;
    let world = sea.world().await;
    world.names(&world.dana, "/far").await;
    world
        .ok("limit", json!({ "ref": "/far/private", "on": true }))
        .await;
    let sam = world.person("Sam").await;
    let share = json!({ "ref": "/far", "user": "sam", "level": "write" });
    world.ok("share", share).await;
    // Like everywhere: there is something closed, and no word about what is in it.
    let all = world
        .run(&sam, "list", json!({ "ref": "/far" }))
        .await
        .unwrap();
    let closed = all["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|it| it["name"] == "private");
    assert_eq!(closed.unwrap()["level"], Value::Null);
    assert_eq!(closed.unwrap()["away"], Value::Null, "{all}");
    for at in [
        "/far/private",
        "/far/private/pay.txt",
        "/far/private/nothing.txt",
    ] {
        for id in ["get", "list", "read", "history"] {
            let no = world.run(&sam, id, json!({ "ref": at })).await;
            assert!(
                matches!(no, Err(Error::NoAccess { .. })),
                "{id} {at}: {no:?}"
            );
        }
    }
    let new = json!({ "in": "/far/private", "name": "x.txt", "text": "x" });
    assert!(world.run(&sam, "create", new).await.is_err());
    world.carry().await;
    assert_eq!(sea.files().len(), FILES.len());
}

/// A server that lets everybody in at the door and never answers.
#[tokio::test(flavor = "multi_thread")]
async fn a_server_that_says_nothing_holds_up_nobody() {
    let door = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .unwrap();
    let port = door.local_addr().unwrap().port();
    let world = World::with(Reach::new().limits(Limits {
        connect: Duration::from_secs(2),
        answer: Duration::from_secs(2),
        silence: Duration::from_secs(2),
        ..Limits::default()
    }))
    .await;
    let began = Instant::now();
    for way in ["s3", "webdav", "sftp", "ftps", "ftp"] {
        let scheme = if matches!(way, "s3" | "webdav") {
            "http://"
        } else {
            ""
        };
        let settings = json!({
            "way": way, "server": format!("{scheme}127.0.0.1:{port}"), "folder": "x",
            "user": USER, "password": PASSWORD,
        });
        let connecting = world.connect(settings);
        let other = async {
            let began = Instant::now();
            world.names(&world.dana, "/").await;
            assert!(began.elapsed() < Duration::from_secs(1));
        };
        let (no, ()) = tokio::join!(connecting, other);
        assert!(no.is_err(), "{way}");
    }
    assert!(
        began.elapsed() < Duration::from_secs(60),
        "{:?}",
        began.elapsed()
    );
}
