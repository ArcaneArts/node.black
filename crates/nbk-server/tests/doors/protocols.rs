//! How Git and calendar apps come in. What they say after that is tried with
//! the real programs, in `nbk-cli`.

use crate::client::{Client, Got, Server};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use nbk_core::ConnectionKind::Key;
use serde_json::{Value, json};

const REFS: &str = "/git/projects/README.md.git/info/refs?service=git-upload-pack";
const ASKS: &str = r#"<propfind xmlns="DAV:"><prop><current-user-principal/></prop></propfind>"#;

fn basic(name: &str, key: &str) -> String {
    format!("Basic {}", STANDARD.encode(format!("{name}:{key}")))
}

/// Git, or any program that only knows a name and a password.
fn app<'a>(server: &'a Server, name: &str, key: &str) -> Client<'a> {
    let mut app = server.stranger();
    app.set("authorization", &basic(name, key));
    app
}

fn words(got: &Got) -> &str {
    std::str::from_utf8(&got.body).expect("words")
}

#[tokio::test]
async fn a_program_reaches_what_it_asks_for() {
    let server = Server::start().await;
    let key = server.core.key("dana", Key);
    let git = app(&server, "dana", &key)
        .with("git-protocol", "version=2")
        .with("cookie", "a=b")
        .with("nbk-dav-base", "/elsewhere");
    let heard = git.get(REFS).await.ok();
    assert_eq!(heard.header("content-type"), "application/x-git-heard");
    assert_eq!(heard.header("cache-control"), "no-store");
    assert_eq!(heard.header("x-content-type-options"), "nosniff");
    let heard = heard.json();
    assert_eq!(
        [
            &heard["node"],
            &heard["by"],
            &heard["method"],
            &heard["path"],
            &heard["query"]
        ],
        [
            "readme",
            "u-dana",
            "GET",
            "info/refs",
            "service=git-upload-pack"
        ]
    );
    // The driver hears what is meant for it, and not how they signed in.
    assert_eq!(heard["headers"]["git-protocol"], "version=2");
    for secret in ["authorization", "cookie", "nbk-dav-base"] {
        assert_eq!(heard["headers"][secret], Value::Null, "{secret}");
    }

    // By its ID, with a body that is larger than anything we hold at once.
    let git = app(&server, "u-dana", &key);
    let body = vec![7; 3_000_000];
    let push = git.send("POST", "/git/node:readme.git/git-receive-pack", body);
    let heard = push.await.ok().json();
    assert_eq!(
        json!([heard["node"], heard["path"], heard["bytes"]]),
        json!(["readme", "git-receive-pack", 3_000_000])
    );

    // The core decides who may, as it does everywhere. Closed, not there, and
    // nothing for Git are one answer.
    let mut answers = Vec::new();
    for path in [
        "/git/legal/contract.md.git/info/refs",
        "/git/node:contract.git/info/refs",
        "/git/node:nothing.git/info/refs",
        "/git/projects/nothing.git/info/refs",
        "/git/projects.git/info/refs",
        "/git/projects/README.md.git/HEAD",
        "/git/projects/README.md.git",
    ] {
        let got = git.get(path).await;
        assert_eq!(got.status, 404, "{path}: {got:?}");
        assert!(got.header("content-type").starts_with("text/plain"));
        assert!(!got.headers.contains_key("www-authenticate"), "{path}");
        answers.push(got.body);
    }
    assert!(answers.iter().all(|one| *one == answers[0]), "{answers:?}");
}

/// It comes from the same address as the app.
#[tokio::test]
async fn what_a_driver_says_is_never_a_page_of_ours() {
    let server = Server::start().await;
    let key = server.core.key("sam", Key);
    let git = app(&server, "sam", &key);
    for (says, name, value) in [
        ("etag: \"1\"", "etag", "\"1\""),
        ("location: /dav/", "location", "/dav/"),
        (
            "content-type: text/html",
            "content-type",
            "application/x-git-heard",
        ),
        (
            "content-type: text/javascript",
            "content-type",
            "application/x-git-heard",
        ),
        (
            "content-type: text/css",
            "content-type",
            "application/x-git-heard",
        ),
        ("set-cookie: nbk=1; Path=/", "set-cookie", ""),
        ("location: https://evil.example/", "location", ""),
        ("location: //evil.example/", "location", ""),
        ("content-security-policy: default-src *", "say", ""),
        ("x-content-type-options: sniff", "say", ""),
    ] {
        let got = git.with("say", says).get(REFS).await.ok();
        assert_eq!(got.header(name), value, "{says}");
        assert_eq!(got.header("x-content-type-options"), "nosniff", "{says}");
        let policy = got.header("content-security-policy");
        assert!(
            policy.starts_with("sandbox; default-src 'none'"),
            "{says}: {policy}"
        );
    }
}

#[tokio::test]
async fn a_calendar_app_finds_where_to_begin() {
    let server = Server::start().await;
    let key = server.core.key("dana", Key);
    let phone = app(&server, "dana", &key).with("depth", "0");
    for method in ["GET", "PROPFIND"] {
        // Before it signs in, since it says nothing.
        let nobody = server.stranger();
        let got = nobody.send(method, "/.well-known/caldav", "").await;
        assert_eq!(
            (got.status.as_u16(), got.header("location")),
            (301, "/dav/")
        );
    }
    for path in ["/dav", "/dav/"] {
        let got = phone.send("PROPFIND", path, ASKS).await;
        assert_eq!(got.status, 207, "{got:?}");
        assert!(words(&got).contains("/dav/me/"), "{got:?}");
    }
    let got = phone.send("OPTIONS", "/dav/", "").await.ok();
    assert!(got.header("dav").contains("calendar-access"), "{got:?}");
    assert!(got.header("allow").contains("MKCALENDAR"), "{got:?}");
    assert_eq!(phone.send("HEAD", "/dav/", "").await.ok().body, "");
}

#[tokio::test]
async fn without_a_key_nobody_hears_what_is_here() {
    let server = Server::start().await;
    let key = server.core.key("sam", Key);
    let accept = json!({"code": "invite-sam", "password": "a long sentence", "app": "A test"});
    let nobody = server.stranger();
    nobody.post("/auth/accept", accept).await.ok();

    let mut cookie = server.stranger();
    cookie.cookies.insert("nbk".into(), key.clone());
    cookie.cookies.insert("__Host-nbk".into(), key.clone());
    let wrong = [
        ("nothing", nobody.clone()),
        ("a cookie", cookie),
        ("a wrong key", app(&server, "sam", "wrong")),
        ("the password", app(&server, "sam", "a long sentence")),
        ("the name of somebody else", app(&server, "dana", &key)),
        ("the name of nobody", app(&server, "nobody", &key)),
        (
            "another way",
            nobody.with("authorization", &format!("Bearer {key}")),
        ),
        ("nonsense", nobody.with("authorization", "Basic ***")),
        ("no colon", nobody.with("authorization", "Basic c2Ft")),
    ];
    let mut answers = Vec::new();
    for (what, who) in &wrong {
        for (method, path) in [
            ("GET", REFS),
            ("GET", "/git/legal/contract.md.git/info/refs"),
            ("POST", "/git/node:contract.git/git-receive-pack"),
            ("GET", "/git/nothing.git/info/refs"),
            ("GET", "/git/nonsense"),
            ("PROPFIND", "/dav/"),
            ("PUT", "/dav/calendars/k29x/a.ics"),
            ("OPTIONS", "/dav/nothing"),
        ] {
            let got = who.send(method, path, "").await;
            assert_eq!(got.status, 401, "{what}, {method} {path}: {got:?}");
            let how = got.header("www-authenticate");
            assert!(how.starts_with("Basic realm="), "{what}: {how}");
            answers.push((how.to_owned(), got.body));
        }
    }
    assert!(answers.iter().all(|one| *one == answers[0]), "{answers:?}");
}

#[tokio::test]
async fn guessing_keys_gets_slow() {
    let server = Server::start().await;
    let key = server.core.key("sam", Key);
    let from = |name: &str, key: &str, network: &str| {
        let app = app(&server, name, key);
        app.with("x-forwarded-for", network)
    };
    // One that asks for many things at once, right from the start.
    let phone = from("sam", &key, "203.0.113.9");
    let asks = (0..40).map(|_| phone.get(REFS));
    for got in futures_util::future::join_all(asks).await {
        got.ok();
    }

    // The same wrong key all day is no guessing.
    let old = from("sam", "an old key", "203.0.113.9");
    for _ in 0..40 {
        assert_eq!(old.get(REFS).await.status, 401);
    }
    // Others are. This does not say whether there is a Sam.
    for name in ["sam", "nobody"] {
        let mut last = 0;
        for n in 0..8 {
            let guess = from(name, &format!("guess {n}"), "198.51.100.4");
            let got = guess.get(REFS).await;
            last = got.status.as_u16();
            if last == 429 {
                assert!(got.header("retry-after").parse::<u32>().unwrap() >= 1);
            }
        }
        assert_eq!(last, 429, "{name}");
    }
    // Neither the phone nor signing in with a password noticed.
    phone.get(REFS).await.ok();
    let accept = json!({"code": "invite-sam", "password": "a long sentence", "app": "A test"});
    let there = server.stranger().with("x-forwarded-for", "198.51.100.4");
    there.post("/auth/accept", accept).await.ok();
}

#[tokio::test]
async fn cutting_off_the_key_ends_it() {
    let server = Server::start().await;
    let (key, other) = (server.core.key("sam", Key), server.core.key("sam", Key));
    let git = app(&server, "sam", &key);
    git.get(REFS).await.ok();
    let bearer = |key: &str| {
        let key = format!("Bearer {key}");
        server.stranger().with("authorization", &key)
    };
    let all = bearer(&other).post("/v1/connections", json!({})).await.ok();
    let id = all.json()[0]["id"].clone();
    let turn = async |on: bool| {
        let set = json!({"id": id, "on": on});
        let done = bearer(&other).post("/v1/set_connection", set).await;
        done.ok();
    };
    turn(false).await;
    for _ in 0..40 {
        let got = git.get(REFS).await;
        assert_eq!(got.status, 401);
        assert!(words(&got).contains("cut this key off"), "{got:?}");
    }
    // Back on, it works again at once, however often it knocked meanwhile.
    turn(true).await;
    git.get(REFS).await.ok();
}

#[tokio::test]
async fn a_browser_is_sent_away() {
    let server = Server::start().await;
    let key = server.core.key("sam", Key);
    let program = app(&server, "sam", &key);
    let ours = server.origin();
    for (name, value) in [
        ("origin", "https://evil.example"),
        ("origin", "null"),
        // Our own pages have no use for it either.
        ("origin", &*ours),
        ("sec-fetch-site", "cross-site"),
        ("sec-fetch-mode", "navigate"),
    ] {
        for who in [&program, &server.stranger()] {
            for (method, path) in [
                ("GET", REFS),
                ("GET", "/git/nothing.git/info/refs"),
                ("POST", "/git/node:readme.git/git-receive-pack"),
                ("PROPFIND", "/dav/"),
                ("DELETE", "/dav/calendars/k29x/"),
            ] {
                let got = who.with(name, value).send(method, path, "").await;
                assert_eq!(got.status, 403, "{name}: {value}, {method} {path}: {got:?}");
                // Or it would ask for a key, keep it, and send it for others.
                assert!(!got.headers.contains_key("www-authenticate"));
                assert!(words(&got).contains("not for a browser"), "{got:?}");
            }
        }
    }
}
