//! Files over a real line, and everything somebody could try with them. The test is
//! the server, also one that somebody took over.

use super::*;
use crate::{Home, Joined, Worker};
use nbk_link::words::{Open, Told, Who, what};
use nbk_link::{Coming, Link, Pair, Pipe, Side, shake};
use serde_json::json;
use std::fs;
use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _, symlink};
use std::path::PathBuf;
use tokio::task::JoinHandle;

/// A folder that is given, one that is not, and one only to look at. The folder of
/// the program is in the one that is given.
struct Rig {
    top: tempfile::TempDir,
    link: Link,
    on: JoinHandle<()>,
}

impl Drop for Rig {
    fn drop(&mut self) {
        self.link.hang_up();
        self.on.abort();
    }
}

impl Rig {
    async fn new() -> Self {
        let top = tempfile::tempdir().unwrap();
        let at = top.path().canonicalize().unwrap();
        for folder in ["sam/notes", "outside", "look", "trash"] {
            fs::create_dir_all(at.join(folder)).unwrap();
        }
        fs::write(at.join("sam/notes/a.md"), "hello").unwrap();
        fs::write(at.join("outside/secret"), "sesame").unwrap();
        fs::write(at.join("look/plan"), "a plan").unwrap();
        let home = Home::open(&at.join("sam/apps/worker")).unwrap();
        let settings = format!(
            "[files]\nto = [\"sam\"]\nfolders = [{:?}, {{ path = {:?}, change = false }}, \
             {:?}, {:?}]\n",
            at.join("sam"),
            at.join("look"),
            // Neither of these is given, whatever the file says.
            at.join("sam/apps/worker"),
            at.join("not there"),
        );
        fs::write(home.settings(), settings).unwrap();
        let (server, me) = (Pair::new().unwrap(), Pair::new().unwrap());
        let joined = Joined {
            server: "http://localhost:1".into(),
            key: server.public(),
            me,
        };
        home.set_joined(&joined).unwrap();
        let bin = at.join("trash");
        let trash: Trash = Arc::new(move |path| {
            let name = path.file_name().unwrap_or_default();
            fs::rename(path, bin.join(name)).map_err(|e| e.to_string())
        });
        let worker = Worker::open(&home, Arc::new(|_: &str| {})).unwrap();
        let worker = worker.giving(what::FILES, Arc::new(Files { trash }));
        let (here, there) = Pipe::pair();
        let on = tokio::spawn(async move {
            let _ = worker.on(there).await;
        });
        let Ok(Coming::Back(shaken)) = shake::answer(here, &server).await else {
            panic!("it does not come back");
        };
        let (link, mut heard) = link::start(shaken, Side::Server, 0);
        heard.recv().await.expect("it says hello");
        let welcome = Told::Welcome {
            node: "k29x".into(),
            name: "workshop".into(),
            organization: "Tidewater".into(),
            by: None,
        };
        link.say(&welcome).await.unwrap();
        tokio::spawn(async move { while heard.recv().await.is_some() {} });
        Self { top, link, on }
    }

    fn at(&self, path: &str) -> PathBuf {
        self.top.path().canonicalize().unwrap().join(path)
    }

    async fn talk(&self) -> Stream {
        let open = Open {
            what: what::FILES.into(),
            who: Who {
                id: "id-of-sam".into(),
                handle: "sam".into(),
                name: "Sam".into(),
                person: None,
            },
            ask: json!({}),
        };
        let mut stream = self.link.open(&open).await.unwrap();
        assert_eq!(said(&mut stream).await, Said::Open {});
        stream
    }
}

async fn said(stream: &mut Stream) -> Said {
    let next = tokio::time::timeout(Duration::from_secs(60), stream.into.next());
    match next.await.expect("an answer").unwrap() {
        Piece::Note(note) => serde_json::from_value(note).unwrap(),
        other => panic!("{other:?}"),
    }
}

async fn ask(stream: &mut Stream, what: Do) -> Said {
    stream.out.note(&what).await.unwrap();
    said(stream).await
}

fn why(said: &Said) -> Why {
    match said {
        Said::No { why, .. } => *why,
        other => panic!("it was done: {other:?}"),
    }
}

async fn all_in(stream: &mut Stream, at: &str) -> Result<Vec<Thing>, Why> {
    let (mut out, mut after) = (Vec::new(), None);
    loop {
        let list = Do::List {
            at: at.into(),
            after: after.take(),
            limit: 1000,
        };
        stream.out.note(&list).await.unwrap();
        let before = out.len();
        loop {
            match said(stream).await {
                Said::Things(some) => out.extend(some),
                Said::Done {} => break,
                no => return Err(why(&no)),
            }
        }
        if out.len() - before < 1000 {
            return Ok(out);
        }
        let last: &Thing = out.last().unwrap();
        after = last.path.rsplit('/').next().map(str::to_owned);
    }
}

async fn names(stream: &mut Stream, at: &str) -> Vec<String> {
    let all = all_in(stream, at).await.unwrap();
    all.into_iter().map(|one| one.path).collect()
}

async fn read(stream: &mut Stream, at: &str, from: u64) -> Result<Vec<u8>, Why> {
    let read = Do::Read {
        at: at.into(),
        from,
        to: None,
        same: None,
    };
    let Said::Head(_) = (match ask(stream, read).await {
        head @ Said::Head(_) => head,
        no => return Err(why(&no)),
    }) else {
        unreachable!()
    };
    let mut out = Vec::new();
    loop {
        match stream.into.next().await.unwrap() {
            Piece::Bytes(bytes) => out.extend(bytes),
            Piece::Note(note) => match serde_json::from_value(note).unwrap() {
                Said::Done {} => return Ok(out),
                no => return Err(why(&no)),
            },
            Piece::End => panic!("it ended"),
        }
    }
}

fn put(at: &str, id: &str, bytes: u64) -> Do {
    Do::Put {
        at: at.into(),
        id: id.into(),
        bytes,
        over: true,
        same: None,
    }
}

async fn write(stream: &mut Stream, at: &str, text: &str) -> Said {
    match ask(stream, put(at, "upload-1", text.len() as u64)).await {
        // Something may be there from an earlier try.
        Said::Have(have) => {
            let rest = &text.as_bytes()[have as usize..];
            stream.out.send(rest).await.unwrap();
            said(stream).await
        }
        other => other,
    }
}

fn get(at: &str) -> Do {
    Do::Get { at: at.into() }
}

fn go(at: &str, to: &str) -> Do {
    Do::Move {
        at: at.into(),
        to: to.into(),
    }
}

fn trash(at: &str) -> Do {
    Do::Trash { at: at.into() }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_folder_is_listed_read_and_changed() {
    let rig = Rig::new().await;
    let mut it = rig.talk().await;
    assert_eq!(names(&mut it, "").await, ["look", "sam"]);
    assert_eq!(names(&mut it, "sam").await, ["sam/apps", "sam/notes"]);
    let Said::One(note) = ask(&mut it, get("sam/notes/a.md")).await else {
        panic!("it is there")
    };
    assert_eq!(
        (note.what, note.bytes, note.change),
        (What::File, Some(5), true)
    );
    assert!(note.changed.unwrap() > 1_700_000_000_000);
    assert_eq!(read(&mut it, "sam/notes/a.md", 0).await.unwrap(), b"hello");
    assert_eq!(read(&mut it, "sam/notes/a.md", 3).await.unwrap(), b"lo");
    assert_eq!(read(&mut it, "sam/notes/a.md", 9).await.unwrap(), b"");

    // New, over what is there, and only over what somebody has seen.
    assert!(matches!(
        write(&mut it, "sam/notes/b.sh", "echo").await,
        Said::One(_)
    ));
    let script = rig.at("sam/notes/b.sh");
    fs::set_permissions(&script, fs::Permissions::from_mode(0o750)).unwrap();
    assert!(matches!(
        write(&mut it, "sam/notes/b.sh", "echo hi").await,
        Said::One(_)
    ));
    assert_eq!(fs::read_to_string(&script).unwrap(), "echo hi");
    assert_eq!(fs::metadata(&script).unwrap().mode() & 0o777, 0o750);
    fs::write(rig.at("sam/notes/a.md"), "hello from somebody else").unwrap();
    let late = Do::Put {
        at: "sam/notes/a.md".into(),
        id: "upload-2".into(),
        bytes: 1,
        over: true,
        same: Some(note.mark),
    };
    assert_eq!(why(&ask(&mut it, late).await), Why::Changed);

    let new = Do::Folder {
        at: "sam/new".into(),
    };
    assert!(matches!(ask(&mut it, new.clone()).await, Said::One(_)));
    assert_eq!(why(&ask(&mut it, new).await), Why::Taken);
    assert!(matches!(
        ask(&mut it, go("sam/notes/b.sh", "sam/new/B.sh")).await,
        Said::One(_)
    ));
    // Another way to write the same name is no other file, also where the disk says so.
    assert!(matches!(
        ask(&mut it, go("sam/new/B.sh", "sam/new/b.sh")).await,
        Said::One(_)
    ));
    assert_eq!(names(&mut it, "sam/new").await, ["sam/new/b.sh"]);
    assert_eq!(
        why(&ask(&mut it, go("sam/notes/a.md", "sam/new/b.sh")).await),
        Why::Taken
    );
    assert_eq!(
        why(&ask(&mut it, go("sam/new", "sam/new/in")).await),
        Why::Other
    );
    assert_eq!(ask(&mut it, trash("sam/new")).await, Said::Done {});
    assert!(rig.at("trash/new/b.sh").exists() && !rig.at("sam/new").exists());

    // What is given only to look at stays as it is.
    assert_eq!(read(&mut it, "look/plan", 0).await.unwrap(), b"a plan");
    let folder = Do::Folder {
        at: "look/new".into(),
    };
    for change in [
        trash("look/plan"),
        go("look/plan", "sam/plan"),
        go("sam/notes", "look/n"),
        folder,
        put("look/plan", "upload-3", 1),
    ] {
        assert_eq!(why(&ask(&mut it, change).await), Why::Closed);
    }
    // And the folders themselves stay where they are.
    assert_eq!(why(&ask(&mut it, trash("sam")).await), Why::Closed);
    assert_eq!(why(&ask(&mut it, go("sam", "sam/sam")).await), Why::Closed);
}

#[tokio::test(flavor = "multi_thread")]
async fn no_path_and_no_link_leads_out() {
    let rig = Rig::new().await;
    let mut it = rig.talk().await;
    let sam = rig.at("sam");
    for (link, to) in [
        ("up", "../outside"),
        ("up-file", "../outside/secret"),
        ("far", "notes/../../outside/secret"),
        ("whole", &*rig.at("outside/secret").display().to_string()),
        ("root", "/"),
        ("two", "up-file"),
        ("round", "round"),
        ("nowhere", "not-there"),
        ("near", "notes/a.md"),
        ("folder", "notes"),
        (
            "whole-near",
            &*rig.at("sam/notes/a.md").display().to_string(),
        ),
    ] {
        symlink(to, sam.join(link)).unwrap();
    }
    for out in [
        "sam/up/secret",
        "sam/up-file",
        "sam/far",
        "sam/whole",
        "sam/root/etc/passwd",
        "sam/two",
        "sam/round",
        "sam/nowhere",
        "sam/../outside/secret",
        "outside/secret",
        "../outside/secret",
        "/etc/passwd",
        "sam//notes/a.md",
        "sam/./notes/a.md",
        "sam/notes/../notes/a.md",
        "",
        "sam/notes/a.md/x",
    ] {
        assert!(read(&mut it, out, 0).await.is_err(), "{out}");
    }
    for near in ["sam/near", "sam/folder/a.md", "sam/whole-near"] {
        assert_eq!(read(&mut it, near, 0).await.unwrap(), b"hello", "{near}");
    }
    let all = all_in(&mut it, "sam").await.unwrap();
    let of = |name: &str| {
        let one = all.iter().find(|one| one.path == format!("sam/{name}"));
        let one = one.unwrap();
        (one.link, one.what, one.bytes)
    };
    // It says that a link leads out, and not to what, nor how large that is.
    for out in ["up", "up-file", "whole", "root", "round", "nowhere"] {
        assert_eq!(of(out), (true, What::Other, None), "{out}");
    }
    assert_eq!(of("folder"), (true, What::Folder, None));
    assert_eq!(of("near"), (true, What::File, Some(5)));

    // Nothing is written through one either, and none is made into something else.
    for out in ["sam/up/new", "sam/up-file", "sam/whole", "sam/far"] {
        assert!(
            matches!(write(&mut it, out, "x").await, Said::No { .. }),
            "{out}"
        );
        assert!(matches!(
            ask(&mut it, go("sam/notes/a.md", &format!("{out}/x"))).await,
            Said::No { .. }
        ));
    }
    assert_eq!(
        fs::read_to_string(rig.at("outside/secret")).unwrap(),
        "sesame"
    );
    assert_eq!(fs::read_dir(rig.at("outside")).unwrap().count(), 1);
    // Through one that stays inside, the file it leads to is written.
    assert!(matches!(
        write(&mut it, "sam/near", "new").await,
        Said::One(_)
    ));
    assert!(fs::symlink_metadata(sam.join("near")).unwrap().is_symlink());
    assert_eq!(fs::read_to_string(sam.join("notes/a.md")).unwrap(), "new");
    // Moving or removing one is about the link, and never about what it leads to.
    assert_eq!(ask(&mut it, trash("sam/up")).await, Said::Done {});
    assert!(rig.at("outside/secret").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn what_changes_between_looking_and_opening_leads_nowhere() {
    let rig = Rig::new().await;
    let mut it = rig.talk().await;
    let (real, aside, link) = (rig.at("sam/d"), rig.at("sam/d-aside"), rig.at("sam/d-link"));
    fs::create_dir(&real).unwrap();
    fs::write(real.join("secret"), "mine").unwrap();
    symlink(rig.at("outside"), &link).unwrap();
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let swaps = stop.clone();
    let swapping = std::thread::spawn(move || {
        let mut times = 0_u32;
        while !swaps.load(std::sync::atomic::Ordering::Relaxed) {
            fs::rename(&real, &aside).unwrap();
            fs::rename(&link, &real).unwrap();
            fs::rename(&real, &link).unwrap();
            fs::rename(&aside, &real).unwrap();
            times += 1;
        }
        times
    });
    let since = std::time::Instant::now();
    let (mut read_it, mut not) = (0, 0);
    while since.elapsed() < Duration::from_secs(2) {
        match read(&mut it, "sam/d/secret", 0).await {
            Ok(text) => {
                assert_eq!(text, b"mine");
                read_it += 1;
            }
            Err(_) => not += 1,
        }
        write(&mut it, "sam/d/written", "x").await;
    }
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    let times = swapping.join().unwrap();
    // Otherwise this shows nothing.
    assert!(
        times > 100 && read_it > 0 && not > 0,
        "{times} {read_it} {not}"
    );
    assert_eq!(fs::read_dir(rig.at("outside")).unwrap().count(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn nobody_gets_to_the_folder_of_the_program() {
    let rig = Rig::new().await;
    // Where its jobs have their files and secrets, next to it.
    fs::create_dir(rig.at("sam/apps/worker-jobs")).unwrap();
    fs::write(rig.at("sam/apps/worker-jobs/key"), "secret").unwrap();
    let mut it = rig.talk().await;
    symlink("apps/worker", rig.at("sam/way")).unwrap();
    symlink(rig.at("sam/apps/worker/key"), rig.at("sam/way-key")).unwrap();
    assert_eq!(names(&mut it, "sam/apps").await, [""; 0]);
    let ours = [
        "sam/apps/worker",
        "sam/way",
        "sam/apps/Worker",
        "sam/APPS/worker",
        "sam/apps/worker-jobs",
    ];
    for at in ours {
        assert!(all_in(&mut it, at).await.is_err(), "{at}");
        for name in ["key", "settings.toml", "log.jsonl", "new"] {
            let file = format!("{at}/{name}");
            assert!(read(&mut it, &file, 0).await.is_err(), "{file}");
            assert!(matches!(write(&mut it, &file, "x").await, Said::No { .. }));
            assert!(matches!(ask(&mut it, trash(&file)).await, Said::No { .. }));
            assert!(matches!(
                ask(&mut it, go(&file, "sam/got")).await,
                Said::No { .. }
            ));
            let into = go("sam/notes/a.md", &file);
            assert!(matches!(ask(&mut it, into).await, Said::No { .. }));
        }
    }
    assert!(read(&mut it, "sam/way-key", 0).await.is_err());
    // Not by moving it, or a folder that it is in, to where it has another path.
    for at in ["sam/apps/worker", "sam/apps"] {
        assert!(
            matches!(ask(&mut it, go(at, "sam/other")).await, Said::No { .. }),
            "{at}"
        );
        assert!(
            matches!(ask(&mut it, trash(at)).await, Said::No { .. }),
            "{at}"
        );
    }
    // Somebody else on this computer did.
    fs::rename(rig.at("sam/apps"), rig.at("sam/else")).unwrap();
    assert!(read(&mut it, "sam/else/worker/key", 0).await.is_err());
    assert_eq!(names(&mut it, "sam/else").await, [""; 0]);
    // Its own folder is not where it was, so it gives nothing to anybody any more.
    let open = Open {
        what: what::FILES.into(),
        who: Who {
            id: "id-of-sam".into(),
            handle: "sam".into(),
            name: String::new(),
            person: None,
        },
        ask: json!({}),
    };
    let mut anew = rig.link.open(&open).await.unwrap();
    assert!(anew.into.next().await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn what_is_no_file_is_not_opened() {
    let rig = Rig::new().await;
    let mut it = rig.talk().await;
    let pipe = rig.at("sam/pipe");
    let made = std::process::Command::new("mkfifo").arg(&pipe).status();
    assert!(made.unwrap().success());
    let _socket = std::os::unix::net::UnixListener::bind(rig.at("sam/s")).unwrap();
    // Opening a pipe that nobody writes to waits for ever.
    let since = std::time::Instant::now();
    for at in ["sam/pipe", "sam/s", "sam/notes"] {
        assert!(read(&mut it, at, 0).await.is_err(), "{at}");
        assert_eq!(why(&write(&mut it, at, "x").await), Why::Taken, "{at}");
    }
    assert!(since.elapsed() < Duration::from_secs(20));
    let all = all_in(&mut it, "sam").await.unwrap();
    let odd = all.iter().filter(|one| one.what == What::Other).count();
    assert_eq!(odd, 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_broken_upload_goes_on_and_is_never_half_there() {
    let rig = Rig::new().await;
    let whole: Vec<u8> = (0..700_000_u32).map(|n| (n / 3) as u8).collect();
    let long = whole.len() as u64;
    let mut it = rig.talk().await;
    assert_eq!(
        ask(&mut it, put("sam/film", "upload-9", long)).await,
        Said::Have(0)
    );
    it.out.send(&whole[..300_000]).await.unwrap();
    // Another one with the same ID, while this one goes on.
    let mut other = rig.talk().await;
    assert_eq!(
        why(&ask(&mut other, put("sam/film", "upload-9", long)).await),
        Why::Other
    );
    drop(it);
    // It is not there yet, and nobody sees what is left of it.
    assert_eq!(names(&mut other, "sam").await, ["sam/apps", "sam/notes"]);
    let mut have = 0;
    for _ in 0..200 {
        match ask(&mut other, put("sam/film", "upload-9", long)).await {
            Said::Have(some) => {
                have = some as usize;
                break;
            }
            _ => tokio::time::sleep(Duration::from_millis(50)).await,
        }
    }
    assert!((200_000..=300_000).contains(&have), "{have}");
    other.out.send(&whole[have..]).await.unwrap();
    assert!(matches!(said(&mut other).await, Said::One(_)));
    assert!(fs::read(rig.at("sam/film")).unwrap() == whole);
    assert_eq!(fs::read_dir(rig.at("sam")).unwrap().count(), 3);

    // Somebody who sends more than they said is not listened to.
    assert_eq!(
        ask(&mut other, put("sam/x", "upload-8", 2)).await,
        Said::Have(0)
    );
    other.out.send(b"abc").await.unwrap();
    assert!(!matches!(other.into.next().await, Ok(Piece::Note(_))));
    assert!(!rig.at("sam/x").exists());
    // An ID that is a path.
    let mut it = rig.talk().await;
    for id in ["../../outside/x", "", "short", "UPPER-CASE", "a/b-c-d-e-f"] {
        assert_eq!(
            why(&ask(&mut it, put("sam/x", id, 1)).await),
            Why::Other,
            "{id}"
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn odd_names_and_long_lists_arrive_whole() {
    let rig = Rig::new().await;
    let mut it = rig.talk().await;
    let folder = rig.at("sam/many");
    fs::create_dir(&folder).unwrap();
    for n in 0..2300 {
        fs::write(folder.join(format!("{n:04}{}", "\u{1}ä".repeat(60))), "").unwrap();
    }
    let all = names(&mut it, "sam/many").await;
    assert_eq!(all.len(), 2300);
    assert!(all.is_sorted() && all[7].starts_with("sam/many/0007\u{1}ä"));
    // None of these is a command to anybody.
    let odd = [
        "-rf",
        "$(touch ran)",
        "; touch ran",
        "a\nb",
        "`touch ran`",
        "%s%n",
        " ",
    ];
    for name in odd {
        let at = format!("sam/notes/{name}");
        assert!(
            matches!(write(&mut it, &at, name).await, Said::One(_)),
            "{name:?}"
        );
        assert_eq!(read(&mut it, &at, 0).await.unwrap(), name.as_bytes());
        assert_eq!(ask(&mut it, trash(&at)).await, Said::Done {});
    }
    assert_eq!(names(&mut it, "sam/notes").await, ["sam/notes/a.md"]);
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::ffi::OsStrExt as _;
        let name = OsStr::from_bytes(b"caf\xe9.txt");
        fs::write(rig.at("sam/notes").join(name), "coffee").unwrap();
        let all = names(&mut it, "sam/notes").await;
        assert_eq!(all.len(), 2);
        assert_eq!(read(&mut it, &all[1], 0).await.unwrap(), b"coffee");
    }
}

/// A name can be written in several ways, and a Mac takes some of them for the same one.
/// The key is not there under any of them.
#[tokio::test(flavor = "multi_thread")]
async fn no_way_to_write_a_name_leads_to_the_key() {
    let rig = Rig::new().await;
    let (plain, apart) = ("W\u{f6}rker \u{212b}", "Wo\u{308}rker A\u{30a}");
    fs::create_dir_all(rig.at("sam/apps/worker/deep")).unwrap();
    fs::write(rig.at("sam/apps/worker/deep/x"), "secret").unwrap();
    // The folder that the program is in has such a name as well.
    fs::create_dir(rig.at("sam").join(plain)).unwrap();
    symlink("../apps/worker", rig.at("sam").join(plain).join("in")).unwrap();
    let mut it = rig.talk().await;
    let ways = [
        "sam/apps/worker",
        "sam/apps/WORKER",
        "sam/apps/wor\u{212a}er",
        "sam/apps/worker\u{200b}",
        "sam/apps/worker.",
        "sam/apps/worker ",
        "sam/apps/worker/deep",
        "sam/Apps/worker/deep",
        "sam/apps/./worker",
        "sam/apps//worker",
        "sam/apps/worker/..namedfork",
        "sam/apps/..namedfork/../worker",
        "sam/apps/%77orker",
        "sam/apps\\worker",
    ];
    for at in ways.iter().map(|at| (*at).to_owned()).chain([
        format!("sam/{plain}/in"),
        format!("sam/{apart}/in"),
        format!("sam/{}/IN", plain.to_uppercase()),
    ]) {
        assert!(all_in(&mut it, &at).await.is_err(), "{at:?}");
        for name in [
            "key",
            "settings.toml",
            "deep/x",
            "x",
            "KEY",
            "key/..namedfork/data",
        ] {
            let file = format!("{at}/{name}");
            assert!(read(&mut it, &file, 0).await.is_err(), "{file:?}");
            let wrote = write(&mut it, &file, "x").await;
            assert!(matches!(wrote, Said::No { .. }), "{file:?}");
        }
        // Of a link, only the link goes.
        if !at.to_lowercase().ends_with("/in") {
            let gone = ask(&mut it, trash(&at)).await;
            assert!(matches!(gone, Said::No { .. }), "{at:?}");
        }
    }
    assert!(rig.at("sam/apps/worker/key").exists());
    assert_eq!(
        fs::read(rig.at("sam/apps/worker/deep/x")).unwrap(),
        b"secret"
    );
}
