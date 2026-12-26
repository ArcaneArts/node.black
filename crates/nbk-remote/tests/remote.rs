//! Devices on a real server, over a line that breaks.

use nbk_core::op::{self, Answer, Op};
use nbk_core::{
    Accounts, Admit, Caller, ConnectionKind, Core, Error, Limits, OPERATIONS, Request, Target,
};
use nbk_driver::{Value, json};
use nbk_remote::{How, Remote, client};
use nbk_server::{Door, Settings as DoorSettings, Web};
use nbk_store::Store;
use nbk_sync::{Clock, Device, Server, Settings, Step};
use nbk_tree::{Kinds, Setup, Tree};
use std::io::{Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::time::{Duration, Instant};
use tokio::runtime::Runtime;

/// A server that can be stopped and started again at the same address.
struct Office {
    folder: tempfile::TempDir,
    running: Option<(Runtime, Tree)>,
    at: SocketAddr,
    line: Line,
}

fn now() -> i64 {
    let since = std::time::SystemTime::UNIX_EPOCH.elapsed().unwrap();
    since.as_millis() as i64
}

fn start(folder: &Path, at: SocketAddr) -> (Runtime, Tree, SocketAddr) {
    let runtime = Runtime::new().unwrap();
    let tree = Tree::open(Setup {
        storage: Arc::new(Store::open(&folder.join("store")).unwrap()),
        drivers: vec![
            Arc::new(nbk_files::Files::default()),
            Arc::new(nbk_users::Users),
        ],
        kinds: Kinds {
            top: "folder".into(),
            users: "folder".into(),
            user: "user".into(),
            file: "file".into(),
        },
        clock: Arc::new(now),
        patience: Duration::from_secs(30),
        trouble: Arc::new(|text| eprintln!("the tree says: {text}")),
    });
    let tree = tree.unwrap();
    let all = Arc::new(tree.clone());
    let settings = DoorSettings {
        address: None,
        uploads: folder.join("uploads"),
        // The same at every start, as the real one has it.
        uploads_key: Some([7; 32]),
        texts: folder.join("texts"),
        web: Web::default(),
        ..DoorSettings::default()
    };
    let door = {
        let _within = runtime.enter();
        Door::new(all.clone(), all, settings).unwrap()
    };
    let listener = runtime.block_on(async {
        for _ in 0..100 {
            match tokio::net::TcpListener::bind(at).await {
                Ok(listener) => return listener,
                Err(_) => tokio::time::sleep(Duration::from_millis(50)).await,
            }
        }
        panic!("{at} is never free");
    });
    let at = listener.local_addr().unwrap();
    runtime.spawn(nbk_server::serve(listener, door, std::future::pending()));
    (runtime, tree, at)
}

impl Office {
    fn new() -> (Self, String) {
        let folder = tempfile::tempdir().unwrap();
        let any = "127.0.0.1:0".parse().unwrap();
        let (runtime, tree, at) = start(folder.path(), any);
        let key = runtime.block_on(async {
            let code = tree.found("Tidewater", "Dana").await.unwrap().code;
            let user = tree
                .accept(&code, nbk_core::WayIn::with_codes(vec!["kept".into()]))
                .await
                .unwrap();
            let new = Admit {
                name: "Dana's Mac".into(),
                kind: ConnectionKind::Device,
                limits: Limits::NONE,
                until: None,
            };
            tree.admit(&user.id, new).await.unwrap().1
        });
        let office = Self {
            line: Line::to(at),
            folder,
            running: Some((runtime, tree)),
            at,
        };
        (office, key)
    }

    fn tree(&self) -> (&Runtime, &Tree) {
        let (runtime, tree) = self.running.as_ref().unwrap();
        (runtime, tree)
    }

    fn enter(&self, key: &str) -> Caller {
        let (runtime, tree) = self.tree();
        runtime.block_on(tree.enter(key, None)).unwrap()
    }

    fn run(&self, who: &Caller, id: &str, input: Value) -> Value {
        let (runtime, tree) = self.tree();
        let op = Op::parse(id, input).unwrap();
        let answer = runtime.block_on(tree.run(who, op.into())).unwrap();
        serde_json::to_value(answer).unwrap()
    }

    /// The server ends in the middle of whatever it does, and starts again.
    fn restart(&mut self) {
        let (runtime, tree) = self.running.take().unwrap();
        drop(tree);
        runtime.shutdown_timeout(Duration::from_secs(5));
        let (runtime, tree, _) = start(self.folder.path(), self.at);
        self.running = Some((runtime, tree));
    }

    fn remote(&self, key: &str, name: &str) -> Remote {
        let notes = self.folder.path().join(name);
        std::fs::create_dir_all(&notes).unwrap();
        let how = How {
            http: client(),
            runtime: self.line.runtime.handle().clone(),
            notes: Some(notes),
        };
        let address = format!("http://{}", self.line.at).parse().unwrap();
        Remote::new(address, key, how)
    }
}

/// The way to the server, which ends after so many bytes, or before the next
/// answer.
struct Line {
    at: SocketAddr,
    /// Bytes that still go to the server before everything is cut.
    left: Arc<AtomicI64>,
    sent: Arc<AtomicU64>,
    /// How many answers still come.
    answers: Arc<AtomicI64>,
    down: Arc<AtomicBool>,
    /// For the clients, so that it does not end with the server.
    runtime: Runtime,
}

impl Line {
    fn to(server: SocketAddr) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let line = Self {
            at: listener.local_addr().unwrap(),
            left: Arc::new(AtomicI64::new(i64::MAX)),
            sent: Arc::default(),
            answers: Arc::new(AtomicI64::new(i64::MAX)),
            down: Arc::default(),
            runtime: Runtime::new().unwrap(),
        };
        let (left, sent, down) = (line.left.clone(), line.sent.clone(), line.down.clone());
        let answers = line.answers.clone();
        std::thread::spawn(move || {
            for from in listener.incoming().flatten() {
                if down.load(Ordering::SeqCst) {
                    continue;
                }
                let Ok(to) = TcpStream::connect(server) else {
                    continue;
                };
                let back = (to.try_clone().unwrap(), from.try_clone().unwrap());
                let down_too = down.clone();
                let (left, sent, down) = (left.clone(), sent.clone(), down.clone());
                std::thread::spawn(move || {
                    pass(from, to, |bytes| {
                        sent.fetch_add(bytes as u64, Ordering::SeqCst);
                        let bytes = bytes as i64;
                        if left.fetch_sub(bytes, Ordering::SeqCst) < bytes {
                            down.store(true, Ordering::SeqCst);
                        }
                        !down.load(Ordering::SeqCst)
                    });
                });
                let (answers, down) = (answers.clone(), down_too);
                std::thread::spawn(move || {
                    pass(back.0, back.1, |_| {
                        if answers.fetch_sub(1, Ordering::SeqCst) <= 0 {
                            down.store(true, Ordering::SeqCst);
                        }
                        !down.load(Ordering::SeqCst)
                    });
                });
            }
        });
        line
    }

    fn breaks_after(&self, bytes: i64) {
        self.left.store(bytes, Ordering::SeqCst);
    }

    fn mend(&self) {
        self.left.store(i64::MAX, Ordering::SeqCst);
        self.answers.store(i64::MAX, Ordering::SeqCst);
        self.down.store(false, Ordering::SeqCst);
    }
}

fn pass(mut from: TcpStream, mut to: TcpStream, may: impl Fn(usize) -> bool) {
    let mut piece = [0; 16 << 10];
    while let Ok(read @ 1..) = from.read(&mut piece) {
        if !may(read) || to.write_all(&piece[..read]).is_err() {
            break;
        }
    }
    let _ = (from.shutdown(Shutdown::Both), to.shutdown(Shutdown::Both));
}

/// A clock that goes a second further each time somebody waits.
#[derive(Default)]
struct Fast(AtomicU64);

impl Clock for Fast {
    fn now(&self) -> i64 {
        now()
    }
    fn running(&self) -> Duration {
        Duration::from_secs(self.0.load(Ordering::SeqCst))
    }
}

struct Actor {
    device: Device,
    clock: Arc<Fast>,
}

fn device(office: &Office, key: &str, name: &str) -> Actor {
    let clock = Arc::new(Fast::default());
    let device = Device::open_with(
        &office.folder.path().join(format!("{name}-device")),
        Arc::new(office.remote(key, name)),
        Settings {
            name: name.into(),
            ..Settings::default()
        },
        clock.clone(),
    );
    Actor {
        device: device.unwrap(),
        clock,
    }
}

impl Actor {
    /// Works until there is nothing to do, or until the line is down.
    fn work(&self, office: &Office) {
        self.device.nudge();
        let mut naps = 5;
        let began = Instant::now();
        while !office.line.down.load(Ordering::SeqCst) {
            assert!(began.elapsed() < Duration::from_secs(90), "it never rests");
            match self.device.step().unwrap() {
                Step::Did => {}
                Step::Idle(_) if naps == 0 => return,
                Step::Idle(_) => {
                    naps -= 1;
                    self.clock.0.fetch_add(120, Ordering::SeqCst);
                }
            }
        }
    }

    fn make(&self, name: &str, bytes: &[u8]) {
        let create = op::Create {
            r#in: "/".parse().unwrap(),
            id: None,
            name: name.into(),
            kind: None,
            input: Default::default(),
            text: None,
            blob: None,
            rename: false,
            dated: None,
        };
        let bytes = Box::new(std::io::Cursor::new(bytes.to_vec()));
        let request = Request::from(Op::from(create));
        self.device.send(request, bytes).unwrap();
    }

    fn bytes(&self, path: &str) -> Vec<u8> {
        let mut out = Vec::new();
        let (_, mut from) = self.device.open_contents(read(path)).unwrap();
        from.read_to_end(&mut out).unwrap();
        out
    }
}

fn read(path: &str) -> op::Read {
    op::Read {
        r#ref: path.parse().unwrap(),
        rev: None,
        blob: None,
        r#as: None,
        from: None,
        to: None,
    }
}

fn many(bytes: usize) -> Vec<u8> {
    (0..bytes).map(|i| (i * 31 % 251) as u8).collect()
}

#[test]
fn two_devices_have_the_same_over_http() {
    let (mut office, key) = Office::new();
    let (mac, phone) = (device(&office, &key, "mac"), device(&office, &key, "phone"));
    let top: Target = "/".parse().unwrap();
    for one in [&mac, &phone] {
        one.device.always(&top, true).unwrap();
        one.work(&office);
    }
    mac.make("plan été, 100%.md", b"one");
    mac.make("empty.txt", b"");
    mac.work(&office);
    phone.work(&office);
    assert_eq!(phone.bytes("/plan été, 100%.md"), b"one");
    assert_eq!(phone.bytes("/empty.txt"), b"");

    // The server ends, and what is written meanwhile waits.
    office.line.down.store(true, Ordering::SeqCst);
    mac.make("later.md", b"written on a train");
    office.restart();
    office.line.mend();
    mac.work(&office);
    phone.work(&office);
    assert_eq!(phone.bytes("/later.md"), b"written on a train");
    let status = mac.device.status().unwrap();
    assert!(status.waiting == 0 && status.stuck.is_empty(), "{status:?}");
}

/// Only what is missing is sent again, also after both sides were ended.
#[test]
fn a_large_file_goes_on_after_cuts() {
    let (mut office, key) = Office::new();
    let bytes = many(20 << 20);
    let mac = device(&office, &key, "mac");
    mac.device.always(&"/".parse().unwrap(), true).unwrap();
    mac.work(&office);
    mac.make("film.mp4", &bytes);
    for cut in [5 << 20, 8 << 20, 5 << 20] {
        office.line.breaks_after(cut);
        mac.work(&office);
        assert!(office.line.down.load(Ordering::SeqCst), "it was cut");
        office.restart();
        office.line.mend();
    }
    mac.work(&office);
    let sent = office.line.sent.load(Ordering::SeqCst);
    // Three cuts cost at most one part each, and the rest are headers.
    let most = bytes.len() as u64 + 3 * (4 << 20) + (1 << 20);
    assert!(sent < most, "{sent} bytes for a file of {}", bytes.len());

    let phone = device(&office, &key, "phone");
    phone.device.always(&"/".parse().unwrap(), true).unwrap();
    phone.work(&office);
    assert!(phone.bytes("/film.mp4") == bytes, "every byte, in order");
}

/// The server does it, and nobody hears that it did. Whatever is done again then
/// is done once.
#[test]
fn lost_answers_make_nothing_twice() {
    let (office, key) = Office::new();
    let mac = device(&office, &key, "mac");
    mac.device.always(&"/".parse().unwrap(), true).unwrap();
    mac.work(&office);
    let mut lost = 0;
    for round in 0..12 {
        mac.make(&format!("{round}.txt"), format!("file {round}").as_bytes());
        // One more answer comes each time, so each of them is lost once.
        office.line.answers.store(round, Ordering::SeqCst);
        mac.work(&office);
        lost += u32::from(office.line.down.load(Ordering::SeqCst));
        office.line.mend();
        mac.work(&office);
    }
    assert!(lost > 4, "only {lost} answers were lost");
    let status = mac.device.status().unwrap();
    assert!(status.waiting == 0 && status.stuck.is_empty(), "{status:?}");
    assert!(status.notes.is_empty(), "{:?}", status.notes);
    let me = office.enter(&key);
    let list = office.run(&me, "list", json!({ "ref": "/" }));
    let files = list["items"].as_array().unwrap().iter();
    let files = files.filter(|one| one["kind"] == "file").count();
    assert_eq!(files, 12, "{list}");
}

/// The server says that something happened, and nobody has to ask for it.
#[test]
fn it_hears_of_others_at_once_and_again_after_a_break() {
    let (mut office, key) = Office::new();
    let mac = device(&office, &key, "mac");
    let phone = Device::open(
        &office.folder.path().join("phone-device"),
        Arc::new(office.remote(&key, "phone")),
        Settings::default(),
    );
    let phone = phone.unwrap();
    let threads = phone.start(2);
    phone.always(&"/".parse().unwrap(), true).unwrap();
    let comes = |office: &Office, name: &str| {
        let me = office.enter(&key);
        let entry = office.run(&me, "get", json!({ "ref": format!("/{name}") }));
        let at: nbk_core::Ref = serde_json::from_value(entry["ref"].clone()).unwrap();
        let began = Instant::now();
        while !phone.is_here(&at.node).unwrap_or(false) {
            assert!(
                began.elapsed() < Duration::from_secs(60),
                "{name} never came"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        began.elapsed()
    };
    mac.make("one.txt", b"one");
    mac.work(&office);
    comes(&office, "one.txt");
    // It listens by now, so the next ones are there long before it would ask.
    let mut fast = 0;
    for name in ["two.txt", "three.txt", "four.txt", "five.txt"] {
        mac.make(name, name.as_bytes());
        mac.work(&office);
        fast += u32::from(comes(&office, name) < Duration::from_secs(2));
    }
    assert!(fast >= 3, "only {fast} of 4 came at once");

    office.line.down.store(true, Ordering::SeqCst);
    office.restart();
    office.line.mend();
    mac.make("six.txt", b"six");
    mac.work(&office);
    comes(&office, "six.txt");

    // Nothing happens any more, and it ends all the same.
    let began = Instant::now();
    phone.stop();
    threads.into_iter().for_each(|one| one.join().unwrap());
    assert!(began.elapsed() < Duration::from_secs(10), "it hangs");
}

fn everything() -> op::Watch {
    op::Watch {
        on: vec![],
        after: None,
    }
}

#[test]
fn listening_says_what_happens_and_when_nothing_does() {
    let (mut office, key) = Office::new();
    let remote = office.remote(&key, "remote");
    let mut heard = remote.watch(everything()).unwrap();
    assert_eq!(heard.next(), Some(None), "nothing happens yet");
    let me = office.enter(&key);
    let entry = office.run(
        &me,
        "create",
        json!({"in": "/", "name": "plan.md", "text": "low tide"}),
    );
    let changed = heard.by_ref().flatten().next();
    let Some(nbk_core::Event::Changed { it, .. }) = changed else {
        panic!("{changed:?}");
    };
    assert_eq!(json!(it.r#ref), entry["entry"]["ref"]);

    office.restart();
    let began = Instant::now();
    assert!(heard.flatten().next().is_none(), "the server is gone");
    assert!(began.elapsed() < Duration::from_secs(10));
    // Cut off is said right away, and not only with the next request.
    let stranger = office.remote("nbk_nobody", "stranger");
    let refused = stranger.watch(everything()).map(|_| ());
    assert_eq!(refused, Err(Error::SignedOut));
    assert!(remote.watch(everything()).is_ok());
}

/// Such as a proxy that does not know connections like that. Then a device asks
/// now and then.
#[test]
fn something_in_between_may_not_let_it_through() {
    let runtime = Runtime::new().unwrap();
    for (says, there) in [
        ("200 OK", true),
        ("404 Not Found", true),
        ("502 Bad Gateway", false),
    ] {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let _ = stream.read(&mut [0; 4096]);
            let _ = write!(stream, "HTTP/1.1 {says}\r\ncontent-length: 2\r\n\r\nno");
        });
        let how = How {
            http: client(),
            runtime: runtime.handle().clone(),
            notes: None,
        };
        let said = Remote::new(address.parse().unwrap(), "key", how).watch(everything());
        let said = said.map(|_| ()).unwrap_err();
        assert_eq!(
            matches!(said, Error::Unsupported { .. }),
            there,
            "{says}: {said}"
        );
        assert_eq!(
            matches!(said, Error::Unavailable { .. }),
            !there,
            "{says}: {said}"
        );
    }
}

#[test]
fn contents_come_whole_or_from_the_middle() {
    let (office, key) = Office::new();
    let remote = office.remote(&key, "remote");
    let bytes = many(10 << 20);
    let create = op::Create {
        r#in: "/".parse().unwrap(),
        // With an ID of ours, sending it twice makes one file.
        id: Some("a-large-file-0001".parse().unwrap()),
        name: "large file.bin".into(),
        kind: None,
        input: Default::default(),
        text: None,
        blob: None,
        rename: false,
        dated: None,
    };
    // Larger than one part, straight through and without a device.
    let request = Request {
        op: create.into(),
        id: Some("once".into()),
    };
    let send = || {
        remote.send(
            request.clone(),
            Box::new(std::io::Cursor::new(bytes.clone())),
        )
    };
    let first = send().unwrap();
    assert_eq!(send().unwrap(), first, "the same request is done once");

    for (from, to) in [(None, None), (Some(7_000_000), None), (Some(5), Some(905))] {
        let ask = op::Read {
            from,
            to,
            ..read("/large file.bin")
        };
        let (contents, mut there) = remote.open(ask).unwrap();
        let mut got = Vec::new();
        there.read_to_end(&mut got).unwrap();
        let from = from.unwrap_or(0) as usize;
        let to = to.map_or(bytes.len(), |to| to as usize);
        assert!(got == bytes[from..to], "from {from} to {to}");
        let blob = contents.blob.unwrap();
        assert_eq!(
            (blob.bytes, contents.name.as_str()),
            (10 << 20, "large file.bin")
        );
        assert_eq!(contents.bytes, Some((to - from) as u64));
    }
    let past = op::Read {
        from: Some(10 << 20),
        ..read("/large file.bin")
    };
    let (_, mut there) = remote.open(past).unwrap();
    assert_eq!(there.read_to_end(&mut Vec::new()).unwrap(), 0);
}

/// The answers of a real server are the types they should be.
#[test]
fn every_answer_can_be_read() {
    let (office, key) = Office::new();
    let remote = office.remote(&key, "remote");
    let dana = office.enter(&key);
    let made = office.run(
        &dana,
        "create",
        json!({ "in": "/", "name": "a.txt", "text": "hi" }),
    );
    let at = made["entry"]["ref"].clone();
    let mut read = 0;
    for op in OPERATIONS {
        let input = match op.id {
            "list" => json!({ "ref": "/" }),
            "search" => json!({ "text": "hi" }),
            "record_changes" => json!({ "ref": at, "after": 0 }),
            "write" => json!({ "ref": at, "text": "hello" }),
            "move" => json!({ "ref": at, "name": "b.txt" }),
            _ => json!({ "ref": at }),
        };
        let input = Op::parse(op.id, input).or_else(|_| Op::parse(op.id, json!({})));
        let Ok(input) = input else { continue };
        if matches!(op.id, "delete" | "trash" | "watch") {
            continue;
        }
        match remote.run(input.into()) {
            Ok(_) => read += 1,
            // Not for a file, or not built yet.
            Err(Error::Unsupported { .. } | Error::Refused { .. } | Error::BadInput { .. }) => {}
            Err(e) => panic!("{}: {e}", op.id),
        }
    }
    assert!(read > 20, "only {read} operations answered");
}

#[test]
fn a_key_that_stops_working_says_so() {
    let (office, key) = Office::new();
    let remote = office.remote(&key, "remote");
    let me = || remote.run(Op::from(op::GetMe {}).into());
    let Ok(Answer::GetMe(it)) = me() else {
        panic!("nobody is there");
    };
    let id = it.through.unwrap().id;
    let dana = office.enter(&key);
    office.run(&dana, "set_connection", json!({ "id": id, "on": false }));
    assert_eq!(me(), Err(Error::CutOff));
    let opened = remote.open(read("/")).map(|_| ());
    assert_eq!(opened, Err(Error::CutOff));
    // Nobody there only means to try again.
    office.line.down.store(true, Ordering::SeqCst);
    let what = "the server".to_owned();
    assert_eq!(me(), Err(Error::Unavailable { what }));
}

/// A page of a proxy, or a server that is starting, is no answer.
#[test]
fn what_is_not_ours_is_not_a_no() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let at = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        let answers = [
            "502 Bad Gateway\r\ncontent-length: 4\r\n\r\noops",
            "200 OK\r\ncontent-length: 13\r\n\r\n<html></html>",
            "429 Too Many Requests\r\ncontent-length: 34\r\n\r\n{\"error\":\"refused\",\"why\":\"too many\"}",
        ];
        for (mut stream, answer) in listener.incoming().flatten().zip(answers) {
            let _ = stream.read(&mut [0; 4096]);
            let _ = write!(stream, "HTTP/1.1 {answer}");
        }
    });
    let runtime = Runtime::new().unwrap();
    let how = How {
        http: client(),
        runtime: runtime.handle().clone(),
        notes: None,
    };
    let remote = Remote::new(format!("http://{at}").parse().unwrap(), "key", how);
    for _ in 0..3 {
        let answer = remote.run(Op::from(op::GetMe {}).into());
        assert!(
            matches!(answer, Err(Error::Unavailable { .. })),
            "{answer:?}"
        );
    }
}

/// Whoever types "tomorrow" on this computer means the day after today here.
#[test]
fn the_server_hears_where_this_computer_is() {
    let (office, key) = Office::new();
    let remote = office.remote(&key, "laptop");
    let me = remote.run(Op::from(op::GetMe {}).into()).unwrap();
    let Answer::GetMe(me) = me else {
        panic!("{me:?}")
    };
    let here = jiff::tz::TimeZone::system();
    let here = here.iana_name().unwrap_or("UTC");
    assert_eq!((me.zone.as_str(), me.zone_chosen), (here, false));
}

/// Apps are updated before servers. One from before marks refuses what it does not
/// know, and leaves out what it cannot say.
#[test]
fn a_server_from_before_marks_is_asked_the_old_way() {
    let ask = op::Changes {
        after: Some(7),
        seen: None,
        limit: Some(5),
    };
    let sent = serde_json::to_value(ask).unwrap();
    assert_eq!(sent, serde_json::json!({ "after": 7, "limit": 5 }));
    let old = serde_json::json!({
        "items": [], "entries": [], "last": 9, "more": false, "access": false
    });
    let page: nbk_core::CaughtUp = serde_json::from_value(old).unwrap();
    assert!(!page.restored && !page.lost_access && page.mark.is_empty());
}
