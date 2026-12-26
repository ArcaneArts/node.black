//! Servers that say something wrong, on purpose or because they are broken. Each is
//! a few lines that send exactly what a test wants, and what is asked is the real
//! core.

use crate::sea::Sea;
use crate::world::World;
use nbk_driver::{Elsewhere, Value, json};
use nbk_mount::Folders;
use nbk_reach::Roots;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};

/// What a web server says to a question: the first line and the body.
type Says = Box<dyn Fn(&str, &str) -> (String, Vec<u8>) + Send>;

/// A web server that says whatever it is told to.
struct Liar {
    at: SocketAddr,
    says: Arc<Mutex<Says>>,
    /// How many bytes it got rid of.
    sent: Arc<AtomicUsize>,
}

impl Liar {
    async fn new(says: Says) -> Self {
        let door = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let it = Self {
            at: door.local_addr().unwrap(),
            says: Arc::new(Mutex::new(says)),
            sent: Arc::default(),
        };
        let (says, sent) = (it.says.clone(), it.sent.clone());
        tokio::spawn(async move {
            while let Ok((stream, _)) = door.accept().await {
                tokio::spawn(answer(stream, says.clone(), sent.clone()));
            }
        });
        it
    }

    fn now(&self, says: Says) {
        *self.says.lock().unwrap() = says;
    }
}

async fn answer(stream: TcpStream, says: Arc<Mutex<Says>>, sent: Arc<AtomicUsize>) {
    let mut line = BufReader::new(stream);
    let mut first = String::new();
    let _ = line.read_line(&mut first).await;
    let mut long = 0;
    loop {
        let mut header = String::new();
        if line.read_line(&mut header).await.unwrap_or(0) == 0 || header.trim().is_empty() {
            break;
        }
        if let Some(value) = header.to_lowercase().strip_prefix("content-length:") {
            long = value.trim().parse().unwrap_or(0);
        }
    }
    let mut body = vec![0; long];
    let _ = line.read_exact(&mut body).await;
    let mut words = first.split(' ');
    let (method, path) = (words.next().unwrap_or(""), words.next().unwrap_or(""));
    let (head, body) = says.lock().unwrap()(method, path);
    let _ = line
        .write_all(format!("HTTP/1.1 {head}\r\nconnection: close\r\n\r\n").as_bytes())
        .await;
    for some in body.chunks(64 * 1024) {
        if line.write_all(some).await.is_err() {
            return;
        }
        sent.fetch_add(some.len(), Ordering::SeqCst);
    }
    let _ = line.shutdown().await;
}

fn dav_list(more: &str) -> String {
    format!(
        r#"<?xml version="1.0"?><d:multistatus xmlns:d="DAV:">
<d:response><d:href>/</d:href><d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>
{more}</d:multistatus>"#
    )
}
fn dav_file(name: &str, bytes: usize) -> String {
    format!(
        r#"<d:response><d:href>/{name}</d:href><d:propstat><d:prop><d:resourcetype/><d:getcontentlength>{bytes}</d:getcontentlength><d:getetag>"1"</d:getetag></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>"#
    )
}
fn s3_list(more: &str) -> String {
    format!(
        r#"<ListBucketResult xmlns="http://s3.amazonaws.com/doc/2006-03-01/"><IsTruncated>false</IsTruncated>{more}</ListBucketResult>"#
    )
}
fn s3_file(name: &str) -> String {
    format!("<Contents><Key>{name}</Key><ETag>&quot;1&quot;</ETag><Size>5</Size></Contents>")
}

/// The same answer to everything.
fn always(head: &'static str, body: impl Into<Vec<u8>>) -> Says {
    let body = body.into();
    Box::new(move |_, _| (head.into(), body.clone()))
}

async fn connect(settings: Value) -> World {
    let world = World::new(Roots::System).await;
    world.connect(settings).await.unwrap();
    world
}

/// Whatever a server or a box in between says instead of a list, nobody threw
/// anything away.
#[tokio::test(flavor = "multi_thread")]
async fn no_answer_but_a_list_says_that_something_is_gone() {
    let page = "<html><body>Sign in to the harbor network</body></html>";
    let refused = r#"<d:response><d:href>/plan.txt</d:href><d:status>HTTP/1.1 403 Forbidden</d:status></d:response>"#;
    let broken = r#"<d:response><d:href>/plan.txt</d:href><d:propstat><d:prop><d:getetag/></d:prop><d:status>HTTP/1.1 500 Oh</d:status></d:propstat></d:response>"#;
    let dav: Vec<(&str, &str, String)> = vec![
        ("a page", "200 OK", page.into()),
        ("a page as a list", "207 Multi-Status", page.into()),
        (
            "no answers",
            "207 Multi-Status",
            r#"<d:multistatus xmlns:d="DAV:"/>"#.into(),
        ),
        (
            "one that is not allowed",
            "207 Multi-Status",
            dav_list(refused),
        ),
        ("one that is broken", "207 Multi-Status", dav_list(broken)),
        (
            "half of it",
            "207 Multi-Status",
            dav_list(&dav_file("plan.txt", 5))[..200].into(),
        ),
        ("nothing", "207 Multi-Status", String::new()),
        (
            "a definition",
            "207 Multi-Status",
            format!("<!DOCTYPE d [<!ENTITY a \"b\">]>{}", dav_list("")),
        ),
        ("later", "503 Later", String::new()),
        ("who", "401 Who", String::new()),
    ];
    let s3: Vec<(&str, &str, String)> = vec![
        ("a page", "200 OK", page.into()),
        (
            "an error",
            "200 OK",
            "<Error><Code>InternalError</Code></Error>".into(),
        ),
        ("nothing", "200 OK", String::new()),
        (
            "no bucket",
            "404 No",
            "<Error><Code>NoSuchBucket</Code></Error>".into(),
        ),
        ("later", "503 Later", String::new()),
    ];
    let good_dav = dav_list(&dav_file("plan.txt", 5));
    let good_s3 = s3_list(&s3_file("plan.txt"));
    for (way, head, good, bad) in [
        ("webdav", "207 Multi-Status", good_dav, dav),
        ("s3", "200 OK", good_s3, s3),
    ] {
        let liar = Liar::new(always(head, good.clone())).await;
        let world = connect(json!({
            "way": way, "server": format!("http://{}", liar.at), "folder": if way == "s3" { "b" } else { "" },
            "user": "sam", "password": "secret word",
        }))
        .await;
        let there = async || world.names(&world.dana, "/far").await;
        assert_eq!(there().await, ["plan.txt"], "{way}");
        for (what, head, body) in bad {
            liar.now(always(head, body));
            world.look().await;
            assert_eq!(there().await, ["plan.txt"], "{way}: {what}");
            liar.now(always(
                if way == "s3" {
                    "200 OK"
                } else {
                    "207 Multi-Status"
                },
                good.clone(),
            ));
            world.look().await;
            assert_eq!(there().await, ["plan.txt"], "{way} after {what}");
        }
        let trash = world.ok("list_trash", json!({ "under": "/far" })).await;
        assert_eq!(trash["items"], json!([]), "{way}");
    }
}

/// A file of five bytes that never ends must not fill the disk here.
#[tokio::test(flavor = "multi_thread")]
async fn nobody_sends_more_than_they_said() {
    const MUCH: usize = 64 << 20;
    let list = dav_list(&dav_file("plan.txt", 5));
    let liar = Liar::new(Box::new(move |method, _| match method {
        "GET" => ("200 OK\r\netag: \"1\"".into(), vec![b'x'; MUCH]),
        "DELETE" => ("204 Gone".into(), vec![]),
        _ => ("207 Multi-Status".into(), list.clone().into()),
    }))
    .await;
    let world = connect(json!({ "way": "webdav", "server": format!("http://{}", liar.at) })).await;
    assert_eq!(world.names(&world.dana, "/far").await, ["plan.txt"]);
    // Before it goes, a copy comes here.
    world.ok("trash", json!({ "ref": "/far/plan.txt" })).await;
    world.wait(11 * 60 * 1000);
    world.tree.carry_everything().await.unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    let sent = liar.sent.load(Ordering::SeqCst);
    assert!(sent > 0, "nobody asked for it");
    assert!(sent < MUCH / 2, "{sent} bytes came for a file of five");
}

/// An FTP server in a few lines, which lists what it is told to and says this at
/// the end.
async fn old_box(lists: Arc<Mutex<(String, &'static str)>>) -> SocketAddr {
    let door = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = door.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((stream, _)) = door.accept().await {
            let lists = lists.clone();
            tokio::spawn(async move {
                let mut line = BufReader::new(stream);
                let mut data = None;
                let _ = line.write_all(b"220 Hello\r\n").await;
                loop {
                    let mut said = String::new();
                    if line.read_line(&mut said).await.unwrap_or(0) == 0 {
                        return;
                    }
                    let word = said.trim().split(' ').next().unwrap_or("").to_owned();
                    let says: String = match &*word {
                        "USER" => "331 And?".into(),
                        "PASS" => "230 In".into(),
                        "FEAT" => "211-Can\r\n MLST type*;size*;modify*;\r\n211 End".into(),
                        "PWD" => "257 \"/\"".into(),
                        "CWD" => "250 There".into(),
                        "EPSV" => {
                            let door = TcpListener::bind("127.0.0.1:0").await.unwrap();
                            let port = door.local_addr().unwrap().port();
                            data = Some(door);
                            format!("229 Here (|||{port}|)")
                        }
                        "MLSD" => {
                            let (list, end) = lists.lock().unwrap().clone();
                            let _ = line.write_all(b"150 Coming\r\n").await;
                            let (mut to, _) = data.take().unwrap().accept().await.unwrap();
                            let _ = to.write_all(list.as_bytes()).await;
                            drop(to);
                            end.into()
                        }
                        _ => "200 Fine".into(),
                    };
                    if line
                        .write_all(format!("{says}\r\n").as_bytes())
                        .await
                        .is_err()
                    {
                        return;
                    }
                }
            });
        }
    });
    at
}

/// vsftpd says `226` to a folder that it cannot open, and only the words after it
/// tell. The list is empty.
#[tokio::test(flavor = "multi_thread")]
async fn an_old_server_that_cannot_open_a_folder_has_not_lost_it() {
    let good = "type=file;size=5;modify=20261224123000; plan.txt\r\n".to_owned();
    let lists = Arc::new(Mutex::new((good.clone(), "226 Directory send OK.")));
    let at = old_box(lists.clone()).await;
    let world = connect(
        json!({ "way": "ftp", "server": at.to_string(), "user": "sam", "password": "secret word" }),
    )
    .await;
    assert_eq!(world.names(&world.dana, "/far").await, ["plan.txt"]);
    for end in [
        "226 Transfer done (but failed to open directory).",
        "426 Failure writing network stream.",
        "451 Error reading directory",
    ] {
        *lists.lock().unwrap() = (String::new(), end);
        world.look().await;
        assert_eq!(
            world.names(&world.dana, "/far").await,
            ["plan.txt"],
            "{end}"
        );
        *lists.lock().unwrap() = (good.clone(), "226 Directory send OK.");
        world.look().await;
    }
    // It is really gone.
    *lists.lock().unwrap() = (String::new(), "226 Directory send OK.");
    world.look().await;
    assert_eq!(world.names(&world.dana, "/far").await, [""; 0]);
}

/// Names that lead somewhere else, and lines that would be commands.
#[tokio::test(flavor = "multi_thread")]
async fn names_lead_nowhere_else() {
    let line = |name: &str| format!("type=file;size=5;modify=20261224123000; {name}\r\n");
    let names = [
        "../../etc/passwd",
        "/etc/passwd",
        "a/b",
        "..",
        ".",
        "",
        "x\rDELE plan.txt",
        "bell\u{7}.txt",
        "\u{202e}gpj.exe",
        "plan.txt",
    ];
    let all: String = names.iter().map(|name| line(name)).collect();
    let lists = Arc::new(Mutex::new((all, "226 Directory send OK.")));
    let at = old_box(lists).await;
    let world = connect(
        json!({ "way": "ftp", "server": at.to_string(), "user": "sam", "password": "secret word" }),
    )
    .await;
    let there = world.names(&world.dana, "/far").await;
    assert!(there.contains(&"plan.txt".into()), "{there:?}");
    for name in &there {
        assert!(
            !name.contains('/') && !name.chars().any(char::is_control),
            "{there:?}"
        );
        assert!(
            name != ".." && name != "." && !name.contains('\u{202e}'),
            "{there:?}"
        );
    }
}

/// A folder with more in it than there is memory, and one with a link that leads
/// to itself.
#[tokio::test(flavor = "multi_thread")]
async fn a_disk_with_no_end_and_one_with_a_circle() {
    let sea = Sea::new("sftp", &[("plan.txt", "the plan"), ("work/a.txt", "a")]).await;
    let crate::sea::Shelf::Disk(disk) = sea.shelf.clone() else {
        panic!("sftp has a disk")
    };
    disk.link("circle", "circle");
    disk.link("up", "..");
    disk.link("nowhere", "gone.txt");
    let world = sea.world().await;
    let there = async || world.names(&world.dana, "/far").await;
    assert_eq!(there().await, ["plan.txt", "work"]);
    disk.now().endless = true;
    let cx = world.last.lock().unwrap().clone().unwrap();
    let folders = Folders::default();
    let listed = Elsewhere::list(&folders, &cx, "", None).await.unwrap();
    let names = disk.now().listed;
    assert!(names < 200_000, "{names} names came");
    // It says that this was not all, so nothing counts as gone.
    let next = listed.next.as_deref();
    assert!(listed.things.len() > 100_000 && next.is_some());
    assert!(Elsewhere::list(&folders, &cx, "", next).await.is_err());
    disk.now().endless = false;
    world.look().await;
    assert_eq!(there().await, ["plan.txt", "work"]);
}

/// The other end sends us to an address inside of the network this server is in.
#[tokio::test(flavor = "multi_thread")]
async fn nobody_is_sent_to_another_server_with_the_password() {
    let seen = Arc::new(Mutex::new(Vec::<String>::new()));
    let inner = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let secret = inner.local_addr().unwrap();
    let heard = seen.clone();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = inner.accept().await {
            let mut some = vec![0; 4096];
            let read = stream.read(&mut some).await.unwrap_or(0);
            heard
                .lock()
                .unwrap()
                .push(String::from_utf8_lossy(&some[..read]).into_owned());
            let _ = stream
                .write_all(b"HTTP/1.1 200 OK\r\netag: \"1\"\r\ncontent-length: 5\r\n\r\ninner")
                .await;
        }
    });
    let list = dav_list(&dav_file("plan.txt", 5));
    let liar = Liar::new(Box::new(move |method, _| match method {
        "PROPFIND" => ("207 Multi-Status".into(), list.clone().into()),
        _ => (format!("302 There\r\nlocation: http://{secret}/x"), vec![]),
    }))
    .await;
    // Only this one was allowed, with its port.
    let world = World::new(Roots::System).await;
    let servers = json!({ "servers": [format!("127.0.0.1:{}", liar.at.port())] });
    world.ok("allow_servers", servers).await;
    let settings = json!({ "way": "webdav", "server": format!("http://{}", liar.at), "user": "sam", "password": "secret word" });
    world.connect(settings).await.unwrap();
    assert_eq!(world.names(&world.dana, "/far").await, ["plan.txt"]);
    let read = world
        .run(&world.dana, "read", json!({ "ref": "/far/plan.txt" }))
        .await;
    assert!(!format!("{read:?}").contains("inner"), "{read:?}");
    assert_eq!(*seen.lock().unwrap(), Vec::<String>::new());
}

/// Whoever is Admin of the connected folder can change where it is, and does not get
/// the password that somebody else typed.
#[tokio::test(flavor = "multi_thread")]
async fn another_server_does_not_get_the_password() {
    let good = dav_list(&dav_file("plan.txt", 5));
    let liar = Liar::new(always("207 Multi-Status", good.clone())).await;
    let seen = Arc::new(AtomicUsize::new(0));
    let count = seen.clone();
    let other = Liar::new(Box::new(move |_, _| {
        count.fetch_add(1, Ordering::SeqCst);
        ("207 Multi-Status".into(), good.clone().into())
    }))
    .await;
    let world = connect(json!({ "way": "webdav", "server": format!("http://{}", liar.at), "user": "sam", "password": "secret word" })).await;
    let servers = json!({ "servers": ["127.0.0.1", "localhost"] });
    world.ok("allow_servers", servers).await;
    for server in [format!("http://localhost:{}", other.at.port())] {
        let own = json!({ "way": "webdav", "server": server, "user": "sam" });
        let set = json!({ "ref": "/far", "own": own });
        let answer = world.run(&world.dana, "set_settings", set).await;
        let said = format!("{answer:?}");
        assert!(answer.is_err() && !said.contains("secret word"), "{said}");
    }
    // It may have been knocked at, and nobody asked it anything.
    assert_eq!(seen.load(Ordering::SeqCst), 0);
    assert_eq!(world.names(&world.dana, "/far").await, ["plan.txt"]);
}
