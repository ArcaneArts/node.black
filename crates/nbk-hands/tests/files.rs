//! The files of a real computer, with the operations that the whole tree has, and a
//! computer that lies.
#![cfg(unix)]
#![allow(dead_code, reason = "each file of tests uses a part of the stage")]

mod stage;

use nbk_core::{Caller, Error};
use nbk_driver::{Value, json};
use nbk_link::files::{Do, Said, Thing, What};
use nbk_link::{Heard, Piece, Stream};
use stage::{Computer, PATIENCE, Stage, soon};
use std::fs;
use std::time::Duration;

/// Sam and a computer that gives them a folder, `home`, with a few things in it.
async fn ready() -> (Stage, Caller, Computer) {
    let stage = Stage::new().await;
    let sam = stage.person("Sam").await;
    stage.share("sam", "write").await;
    let home = stage.path("home");
    fs::create_dir_all(home.join("notes/deep")).unwrap();
    fs::write(home.join("notes/a.md"), "hello").unwrap();
    fs::write(home.join("notes/deep/b.txt"), "deep").unwrap();
    let settings = format!(
        "[files]\nto = [\"sam\"]\nfolders = [{:?}]\n[terminal]\nto = [\"sam\"]\n",
        home.canonicalize().unwrap()
    );
    let computer = stage.computer(&settings).await;
    (stage, sam, computer)
}

fn names(page: &Value) -> Vec<&str> {
    let items = page["items"].as_array().unwrap();
    items
        .iter()
        .map(|one| one["name"].as_str().unwrap())
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_on_a_computer_is_like_any_other() {
    let (stage, sam, computer) = ready().await;
    let list = async |at: &str| stage.ok(&sam, "list", json!({ "ref": at })).await;
    assert_eq!(names(&list("/work/workshop").await), ["home"]);
    let notes = list("/work/workshop/home/notes").await;
    assert_eq!(names(&notes), ["a.md", "deep"]);
    let note = &notes["items"][0];
    assert_eq!(note["ref"], format!("{}/home/notes/a.md", computer.at));
    assert_eq!((&note["kind"], &note["bytes"]), (&json!("file"), &json!(5)));
    let above = note["above"].as_array().unwrap().iter();
    let above: Vec<_> = above.map(|one| one["name"].as_str().unwrap()).collect();
    assert_eq!(
        above[above.len() - 4..],
        ["work", "workshop", "home", "notes"]
    );
    assert_eq!(notes["items"][1]["holds_nodes"], true);

    let at = "/work/workshop/home/notes/a.md";
    let read = stage.ok(&sam, "read", json!({ "ref": at })).await;
    assert_eq!(
        (&read["text"], &read["name"]),
        (&json!("hello"), &json!("a.md"))
    );
    let part = json!({ "ref": at, "from": 1, "to": 3 });
    assert_eq!(stage.read(&sam, part).await.unwrap(), b"el");

    // Written, made, with a name that is taken, moved, and thrown away.
    let write = json!({ "ref": at, "text": "new" });
    assert_eq!(stage.ok(&sam, "write", write).await["bytes"], 3);
    let new = json!({ "in": "/work/workshop/home/notes", "name": "a.md", "kind": "file" });
    let taken = stage.run(&sam, "create", new.clone()).await;
    assert!(matches!(taken, Err(Error::Taken { name }) if name == "a.md"));
    let mut free = new.clone();
    free["rename"] = true.into();
    let made = stage
        .send(&sam, "create", free, b"other".to_vec())
        .await
        .unwrap();
    assert_eq!(made["entry"]["name"], "a 2.md");
    let folder = json!({ "in": "/work/workshop/home", "name": "new", "kind": "folder" });
    let folder = stage.ok(&sam, "create", folder).await["entry"]["ref"].clone();
    let go = json!({ "ref": made["entry"]["ref"], "to": folder, "name": "c.md" });
    let moved = stage.ok(&sam, "move", go).await;
    assert_eq!(moved["ref"], format!("{}/home/new/c.md", computer.at));
    assert_eq!(fs::read(stage.path("home/new/c.md")).unwrap(), b"other");
    stage.ok(&sam, "trash", json!({ "ref": folder })).await;
    assert_eq!(names(&list("/work/workshop/home").await), ["notes"]);
    assert!(stage.path("bin/new/c.md").exists());

    // Only what can be on a computer goes there, and nothing by moving it.
    let table = json!({ "in": "/work/workshop/home", "name": "x", "kind": "computer" });
    assert!(matches!(
        stage.run(&sam, "create", table).await,
        Err(Error::Refused { .. })
    ));
    for go in [
        json!({ "ref": at, "to": "/work" }),
        json!({ "ref": "/work/workshop", "to": "/work/workshop/home" }),
    ] {
        assert!(matches!(
            stage.run(&sam, "move", go).await,
            Err(Error::Refused { .. })
        ));
    }
    for name in ["../x", "a/b", "..", ""] {
        let bad = json!({ "in": "/work/workshop/home", "name": name, "kind": "folder" });
        assert!(matches!(
            stage.run(&sam, "create", bad).await,
            Err(Error::BadInput { .. })
        ));
    }
    // What somebody says about one would be read by all who see the computer.
    let say = json!({ "ref": at, "text": "look" });
    assert!(matches!(
        stage.run(&sam, "comment", say).await,
        Err(Error::Unsupported { .. })
    ));
    // Going through all this was one or two uses, and not one for each step.
    let uses = stage.ok(&sam, "uses", json!({ "ref": computer.at })).await;
    let count = uses["items"].as_array().unwrap().len();
    assert!((1..=3).contains(&count), "{count}");
}

#[tokio::test(flavor = "multi_thread")]
async fn nobody_without_access_hears_of_a_file() {
    let (stage, sam, computer) = ready().await;
    let (lee, kim, noor) = (
        stage.person("Lee").await,
        stage.person("Kim").await,
        stage.person("Noor").await,
    );
    stage.share("lee", "write").await;
    stage.share("kim", "read").await;
    let (there, not) = ("home/notes/a.md", "home/notes/nothing.md");
    let asks = |path: &str| {
        let at = format!("{}/{path}", computer.at);
        let folder = at.rsplit_once('/').unwrap().0.to_owned();
        [
            ("get", json!({ "ref": at })),
            ("read", json!({ "ref": at })),
            ("list", json!({ "ref": folder })),
            ("write", json!({ "ref": at, "text": "x" })),
            (
                "create",
                json!({ "in": folder, "name": "x", "kind": "folder" }),
            ),
            ("move", json!({ "ref": at, "name": "x" })),
            ("trash", json!({ "ref": at })),
            ("copy", json!({ "from": [at], "to": "/work" })),
        ]
    };
    for who in [&lee, &kim, &noor] {
        for ((op, one), (_, other)) in asks(there).into_iter().zip(asks(not)) {
            let one = stage.run(who, op, one).await.unwrap_err();
            let other = stage.run(who, op, other).await.unwrap_err();
            // The same for a file that is there and for one that is not.
            assert_eq!(one, other, "{op}");
            let text = one.to_string();
            assert!(
                !text.contains("a.md") && !text.contains("notes"),
                "{op}: {text}"
            );
        }
        let read = json!({ "ref": format!("{}/{there}", computer.at) });
        assert!(stage.read(who, read).await.is_err());
    }
    // The computer says no to Lee, and Read shows Kim a computer with nothing in it.
    let list = json!({ "ref": computer.at });
    let no = stage.run(&lee, "list", list.clone()).await.unwrap_err();
    assert!(
        no.to_string().contains("does not give files to lee"),
        "{no}"
    );
    assert_eq!(stage.ok(&kim, "list", list).await["items"], json!([]));
    assert_eq!(fs::read(stage.path("home/notes/a.md")).unwrap(), b"hello");
    assert_eq!(fs::read_dir(stage.path("home/notes")).unwrap().count(), 2);

    // Somebody who had it a moment ago, with a stream that is still open.
    let read = json!({ "ref": format!("{}/{there}", computer.at) });
    stage.ok(&sam, "read", read.clone()).await;
    stage.unshare("sam").await;
    assert!(stage.run(&sam, "read", read).await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_large_file_goes_on_after_a_break() {
    let (stage, sam, mut computer) = ready().await;
    let whole: Vec<u8> = (0..24_000_000_u32).map(|n| ((n * 31) >> 7) as u8).collect();
    fs::write(stage.path("home/film"), &whole).unwrap();
    let film = json!({ "ref": format!("{}/home/film", computer.at) });
    let reading = stage.read(&sam, film.clone());
    let breaking = async {
        for _ in 0..2 {
            tokio::time::sleep(Duration::from_millis(40)).await;
            computer.hang_up();
            stage.is_here(&computer, false).await;
            stage.connect(&mut computer).await;
        }
    };
    let (read, ()) = tokio::join!(reading, breaking);
    assert!(read.unwrap() == whole);

    let new = json!({ "in": format!("{}/home", computer.at), "name": "copy", "kind": "file" });
    let writing = stage.send(&sam, "create", new, whole.clone());
    let breaking = async {
        tokio::time::sleep(Duration::from_millis(60)).await;
        computer.hang_up();
        stage.is_here(&computer, false).await;
        stage.connect(&mut computer).await;
    };
    let (made, ()) = tokio::join!(writing, breaking);
    assert_eq!(made.unwrap()["entry"]["name"], "copy");
    assert!(fs::read(stage.path("home/copy")).unwrap() == whole);
    // Nothing is left of the first try, on either side.
    assert_eq!(fs::read_dir(stage.path("home")).unwrap().count(), 3);
    assert_eq!(fs::read_dir(stage.path("hands")).unwrap().count(), 0);

    // It is another file when the computer is back. Two halves are no whole.
    let reading = stage.read(&sam, film);
    let changing = async {
        tokio::time::sleep(Duration::from_millis(40)).await;
        computer.hang_up();
        fs::write(stage.path("home/film"), vec![0; whole.len()]).unwrap();
        stage.is_here(&computer, false).await;
        stage.connect(&mut computer).await;
    };
    let (read, ()) = tokio::join!(reading, changing);
    // It may have been quicker than the break.
    assert!(read.is_err() || read.is_ok_and(|read| read == whole));
}

async fn copied(stage: &Stage, who: &Caller, from: Value, to: &str) -> Value {
    let copy = json!({ "from": from, "to": to });
    let id = stage.ok(who, "copy", copy).await["id"].clone();
    let now = async || {
        let all = stage.ok(who, "copies", json!({})).await;
        let mut all = all.as_array().unwrap().iter();
        all.find(|one| one["id"] == id).unwrap().clone()
    };
    soon(async || now().await["busy"] == false).await;
    now().await
}

#[tokio::test(flavor = "multi_thread")]
async fn folders_are_copied_both_ways() {
    let (stage, sam, computer) = ready().await;
    let home = stage.path("home");
    std::os::unix::fs::symlink("..", home.join("notes/round")).unwrap();
    std::os::unix::fs::symlink("a.md", home.join("notes/near.md")).unwrap();
    fs::write(home.join("notes/c\u{202e}d"), "odd").unwrap();
    let notes = format!("{}/home/notes", computer.at);
    let done = copied(&stage, &sam, json!([notes]), "/work").await;
    assert_eq!(
        (&done["why"], &done["files"]),
        (&json!(null), &json!(3)),
        "{done}"
    );
    // A folder that leads to where it is would never end, and one name cannot be here.
    let left: Vec<_> = done["left_out"].as_array().unwrap().iter().collect();
    let left: Vec<_> = left
        .iter()
        .map(|one| one["path"].as_str().unwrap())
        .collect();
    assert_eq!(left, ["notes/c\u{202e}d", "notes/round"]);
    let read = async |at: &str| {
        let read = stage.ok(&sam, "read", json!({ "ref": at })).await;
        read["text"].as_str().unwrap().to_owned()
    };
    assert_eq!(read("/work/notes/a.md").await, "hello");
    assert_eq!(read("/work/notes/near.md").await, "hello");
    assert_eq!(read("/work/notes/deep/b.txt").await, "deep");

    // And back, beside what is there. What is no file has nowhere to go.
    let to = format!("{}/home", computer.at);
    let other = json!({ "in": "/work", "name": "other", "kind": "computer" });
    stage.ok(&stage.dana, "create", other).await;
    let from = json!(["/work/notes", "/work/other"]);
    let done = copied(&stage, &sam, from, &to).await;
    assert_eq!(done["files"], 3, "{done}");
    assert_eq!(done["left_out"][0]["path"], "other");
    assert_eq!(fs::read(home.join("notes 2/deep/b.txt")).unwrap(), b"deep");
    // On the same computer as well, and never into itself.
    let done = copied(&stage, &sam, json!([format!("{to}/notes 2/deep")]), &to).await;
    assert_eq!(done["files"], 1);
    assert_eq!(fs::read(home.join("deep/b.txt")).unwrap(), b"deep");
    let into = json!({ "from": [notes], "to": format!("{notes}/deep") });
    assert!(matches!(
        stage.run(&sam, "copy", into).await,
        Err(Error::Refused { .. })
    ));
    // Nobody else hears of it, and neither does another device.
    let other = stage.device(&sam).await;
    for who in [&stage.dana, &other] {
        assert_eq!(stage.ok(who, "copies", json!({})).await, json!([]));
        let stop = json!({ "id": done["id"] });
        assert!(stage.run(who, "stop_copy", stop).await.is_err());
    }
}

/// A computer that answers what a test wants.
async fn answers(heard: &mut tokio::sync::mpsc::Receiver<Heard>) -> Stream {
    let next = tokio::time::timeout(PATIENCE, heard.recv()).await.unwrap();
    let Some(Heard::Opened(open, stream)) = next else {
        panic!("nobody wants anything");
    };
    assert_eq!(open.what, "files");
    stream.out.note(&Said::Open {}).await.unwrap();
    stream
}

async fn asked(stream: &mut Stream) -> Do {
    match stream.into.next().await.unwrap() {
        Piece::Note(note) => serde_json::from_value(note).unwrap(),
        other => panic!("{other:?}"),
    }
}

fn thing(path: &str, bytes: u64) -> Thing {
    Thing {
        path: path.into(),
        what: What::File,
        link: false,
        bytes: Some(bytes),
        changed: Some(i64::MAX),
        mark: "m".into(),
        change: true,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_computer_that_lies_fools_nobody_else() {
    let stage = Stage::new().await;
    let sam = stage.person("Sam").await;
    stage.share("sam", "write").await;
    let (at, _me, _link, mut heard) = stage.join().await;
    let listing = stage.ok(
        &sam,
        "list",
        json!({ "ref": format!("{at}/home"), "limit": 5 }),
    );
    let lying = async {
        let mut stream = answers(&mut heard).await;
        assert!(matches!(asked(&mut stream).await, Do::List { .. }));
        // Things that are somewhere else, or nowhere.
        let things = ["home/fine", "home/a/b", "other/x", "home/", "../up"];
        let things = things.map(|path| thing(path, 1)).to_vec();
        stream.out.note(&Said::Things(things)).await.unwrap();
        stream.out.note(&Said::Done {}).await.unwrap();
        stream
    };
    let (listed, mut stream) = tokio::join!(listing, lying);
    assert_eq!(names(&listed), ["fine"]);

    // More than it said there is, which would end up in somebody else's part.
    let reading = stage.read(&sam, json!({ "ref": format!("{at}/home/fine") }));
    let lying = async {
        assert!(matches!(
            asked(&mut stream).await,
            Do::Read { to: Some(0), .. }
        ));
        stream
            .out
            .note(&Said::Head(thing("home/fine", 3)))
            .await
            .unwrap();
        stream.out.note(&Said::Done {}).await.unwrap();
        // The contents come over a stream for long things, which may be the same one.
        let read = tokio::select! {
            read = asked(&mut stream) => read,
            mut other = answers(&mut heard) => {
                let read = asked(&mut other).await;
                std::mem::swap(&mut stream, &mut other);
                read
            }
        };
        assert!(matches!(
            read,
            Do::Read {
                from: 0,
                to: Some(3),
                ..
            }
        ));
        stream
            .out
            .note(&Said::Head(thing("home/fine", 3)))
            .await
            .unwrap();
        stream.out.send(b"much more").await.unwrap();
        let _ = stream.out.note(&Said::Done {}).await;
    };
    let (read, ()) = tokio::join!(reading, lying);
    assert!(read.is_err(), "{read:?}");
}

/// A copy looks like what it was made from, and has a picture of its own.
#[tokio::test(flavor = "multi_thread")]
async fn a_copy_keeps_the_color_and_the_picture() {
    let (stage, sam, _) = ready().await;
    let make = async |at: &str, name: &str, kind: &str| {
        let new = json!({ "in": at, "name": name, "kind": kind });
        stage.ok(&sam, "create", new).await["entry"]["ref"].clone()
    };
    let boats = make("/work", "boats", "folder").await;
    let list = make("/work/boats", "list.txt", "file").await;
    make("/work", "copies", "folder").await;
    let mut picture = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x10\0\0\0\x10".to_vec();
    picture.resize(300, 1);
    let blob = stage.send(&sam, "upload", json!({}), picture.clone()).await;
    let blob = blob.unwrap()["id"].clone();
    let teal = json!({ "hue": 180, "saturation": 100 });
    let look = json!({ "ref": boats, "color": teal, "picture": blob });
    stage.ok(&sam, "customize", look).await;
    let look = json!({ "ref": list, "emoji": "\u{26f5}" });
    stage.ok(&sam, "customize", look).await;

    let done = copied(&stage, &sam, json!([boats]), "/work/copies").await;
    assert_eq!(
        (&done["why"], &done["left_out"]),
        (&json!(null), &json!([]))
    );
    // What it was made from may be gone for good, with everything it had.
    stage.ok(&sam, "trash", json!({ "ref": boats })).await;
    let get = async |at: &str| stage.ok(&sam, "get", json!({ "ref": at })).await;
    let copy = get("/work/copies/boats").await;
    assert_eq!(
        (&copy["look"]["color"], &copy["look"]["picture"]),
        (&teal, &blob)
    );
    let read = json!({ "ref": copy["ref"], "blob": blob });
    assert_eq!(stage.read(&sam, read).await.unwrap(), picture);
    let inside = get("/work/copies/boats/list.txt").await;
    assert_eq!(inside["look"]["emoji"], "\u{26f5}");
}

/// Somebody reads slowly, and may not any more. What is on its way arrives, and then it is
/// over. The same for a copy into the tree.
#[tokio::test(flavor = "multi_thread")]
async fn whoever_loses_access_in_the_middle_of_a_file_does_not_get_the_rest() {
    use std::io::Read as _;
    let (stage, sam, computer) = ready().await;
    let long = 60_000_000;
    fs::write(stage.path("home/film"), vec![7; long]).unwrap();
    for n in 0..200 {
        fs::create_dir_all(stage.path("home/many")).unwrap();
        fs::write(stage.path(&format!("home/many/{n:03}")), vec![1; 300_000]).unwrap();
    }
    let at = format!("{}/home", computer.at);
    let read = json!({ "ref": format!("{at}/film") });
    let nbk_core::Op::Read(read) = nbk_core::Op::parse("read", read).unwrap() else {
        panic!("another operation");
    };
    let (_, mut bytes) = nbk_core::Core::open(&stage.hands, &sam, read)
        .await
        .unwrap();
    let first = tokio::task::spawn_blocking(move || {
        bytes.read_exact(&mut vec![0; 1_000_000]).unwrap();
        bytes
    });
    let mut bytes = first.await.unwrap();
    let copy = json!({ "from": [format!("{at}/many")], "to": "/work" });
    stage.ok(&sam, "copy", copy).await;

    stage.unshare("sam").await;
    tokio::time::sleep(Duration::from_secs(3)).await;
    let rest = tokio::task::spawn_blocking(move || {
        let mut rest = Vec::new();
        let done = bytes.read_to_end(&mut rest);
        (done.is_err(), rest.len())
    });
    let (broke, more) = rest.await.unwrap();
    assert!(broke && more < 5_000_000, "{broke} {more} of {long}");
    soon(async || stage.ok(&sam, "copies", json!({})).await[0]["busy"] == false).await;
    let copies = stage.ok(&sam, "copies", json!({})).await;
    assert!(copies[0]["files"].as_u64().unwrap() < 200, "{copies}");
}
