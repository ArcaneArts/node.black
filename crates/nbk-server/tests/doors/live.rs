//! A connection that stays open, with a client that somebody else wrote.

use crate::client::{Client, Server};
use crate::stand_in::CATCH_UP;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use std::time::Duration;
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::{Error, Message};
use tokio_tungstenite::{WebSocketStream, client_async};

pub struct Line(WebSocketStream<TcpStream>);

/// Opens one with the headers and cookies of a client. Gives the status if that
/// is refused.
async fn open(server: &Server, client: &Client<'_>) -> Result<Line, u16> {
    open_at(server, client, "/v1/live").await
}

pub async fn open_at(server: &Server, client: &Client<'_>, path: &str) -> Result<Line, u16> {
    let stream = TcpStream::connect(server.at).await.expect("connects");
    let mut ask = format!("ws://{}{path}", server.at)
        .into_client_request()
        .expect("an address");
    for (name, value) in client.all_headers() {
        let name: hyper::header::HeaderName = name.parse().expect("a name");
        ask.headers_mut()
            .insert(name, value.parse().expect("a value"));
    }
    match client_async(ask, stream).await {
        Ok((line, _)) => Ok(Line(line)),
        Err(Error::Http(no)) => Err(no.status().as_u16()),
        Err(e) => panic!("{e}"),
    }
}

impl Line {
    pub async fn say(&mut self, what: Value) {
        let text = Message::text(what.to_string());
        self.0.send(text).await.expect("sent");
    }

    async fn hear(&mut self) -> Message {
        loop {
            let next = tokio::time::timeout(Duration::from_secs(10), self.0.next()).await;
            let next = next.expect("it says something").expect("it is open");
            match next.expect("it is fine") {
                Message::Ping(_) | Message::Pong(_) => {}
                other => return other,
            }
        }
    }

    pub async fn next(&mut self) -> Value {
        match self.hear().await {
            Message::Text(text) => serde_json::from_str(&text).expect("JSON"),
            other => panic!("{other:?}"),
        }
    }

    /// Starts to watch, and waits until the server listens.
    async fn watch(&mut self, mut ask: Value) {
        ask["op"] = "watch".into();
        let id = ask["id"].clone();
        self.say(ask).await;
        assert_eq!(self.next().await, json!({"id": id, "ok": {}}));
    }

    /// Why it was closed.
    pub async fn closed(&mut self) -> u16 {
        match self.hear().await {
            Message::Close(Some(why)) => why.code.into(),
            other => panic!("{other:?}"),
        }
    }

    /// The next thing it says, or why it was closed.
    pub async fn next_or_end(&mut self) -> Result<Value, u16> {
        match self.hear().await {
            Message::Text(text) => Ok(serde_json::from_str(&text).expect("JSON")),
            Message::Close(Some(why)) => Err(why.code.into()),
            other => panic!("{other:?}"),
        }
    }

    /// Why it was closed, after whatever else it still had to say.
    pub async fn closed_at_last(&mut self) -> u16 {
        loop {
            match self.hear().await {
                Message::Close(Some(why)) => return why.code.into(),
                Message::Text(_) => {}
                other => panic!("{other:?}"),
            }
        }
    }

    /// Whether nothing comes for a moment.
    async fn quiet(&mut self) -> bool {
        let next = tokio::time::timeout(Duration::from_millis(300), self.0.next());
        next.await.is_err()
    }
}

async fn write(server: &Server, name: &str) {
    let sam = server.program("sam");
    let path = format!("/v1/write?ref=/{name}");
    sam.send("POST", &path, "new").await.ok();
}

#[tokio::test]
async fn calls_are_answered_by_their_id() {
    let server = Server::start().await;
    let mut line = open(&server, &server.program("claude")).await.ok().unwrap();
    line.say(json!({"id": 1, "op": "get", "ref": "/projects"}))
        .await;
    let got = line.next().await;
    assert_eq!(
        (&got["id"], &got["ok"]["name"]),
        (&json!(1), &json!("projects"))
    );
    // The same errors as everywhere, with the same words.
    line.say(json!({"id": "b", "op": "get", "ref": "/legal"}))
        .await;
    let want =
        json!({"error": "no_access", "needs": "read", "message": "no access: this needs Read"});
    assert_eq!(line.next().await, json!({"id": "b", "error": want}));
    for (ask, field) in [
        (
            json!({"id": 3, "op": "list", "ref": "/", "limt": 1}),
            "limt",
        ),
        (json!({"id": 3, "ref": "/"}), "op"),
    ] {
        line.say(ask).await;
        assert_eq!(line.next().await["error"]["field"], field);
    }
    line.say(json!({"id": 4, "op": "read", "ref": "/projects/README.md"}))
        .await;
    assert_eq!(line.next().await["ok"]["text"], "# Launch\n");
    // Many at once, each answered once.
    for id in 0..200 {
        line.say(json!({"id": id, "op": "me"})).await;
    }
    let mut ids = Vec::new();
    for _ in 0..200 {
        ids.push(line.next().await["id"].as_i64().expect("its id"));
    }
    ids.sort_unstable();
    assert_eq!(ids, (0..200).collect::<Vec<_>>());
}

#[tokio::test]
async fn a_change_arrives_by_itself_and_only_where_one_may_look() {
    let server = Server::start().await;
    let mut line = open(&server, &server.program("claude")).await.ok().unwrap();
    line.watch(json!({"id": 7})).await;
    assert!(line.quiet().await);
    write(&server, "legal/contract.md").await;
    write(&server, "projects/README.md").await;
    let got = line.next().await;
    assert_eq!(
        (&got["id"], &got["event"]["type"]),
        (&json!(7), &json!("changed"))
    );
    assert_eq!(
        got["event"]["it"]["name"], "README.md",
        "and nothing of the contract"
    );
    // It says no more after that, and the ID is free again.
    line.say(json!({"id": 7, "stop": true})).await;
    line.say(json!({"id": 1, "op": "me"})).await;
    line.next().await;
    write(&server, "projects/README.md").await;
    assert!(line.quiet().await);
    line.watch(json!({"id": 7, "on": ["/projects"]})).await;
    line.say(json!({"id": 7, "op": "watch"})).await;
    assert_eq!(line.next().await["error"]["field"], "id");
    line.say(json!({"id": 8, "op": "watch", "on": ["/legal"]}))
        .await;
    assert_eq!(line.next().await["error"]["error"], "no_access");
}

#[tokio::test]
async fn after_a_break_nothing_is_missing_and_nothing_floods() {
    let server = Server::start().await;
    let sam = server.program("sam");
    for _ in 0..5 {
        write(&server, "projects/README.md").await;
    }
    let mut line = open(&server, &sam).await.ok().unwrap();
    line.watch(json!({"id": 1, "after": 2})).await;
    for number in 3..=5 {
        assert_eq!(line.next().await["event"]["it"]["change"], number);
    }
    assert!(line.quiet().await);
    drop(line);
    for _ in 0..=CATCH_UP {
        write(&server, "projects/README.md").await;
    }
    let mut line = open(&server, &sam).await.ok().unwrap();
    line.watch(json!({"id": 1, "after": 5})).await;
    assert_eq!(line.next().await["event"], json!({"type": "behind"}));
    assert!(line.quiet().await, "that says it all");
}

#[tokio::test]
async fn another_site_cannot_open_one_with_our_cookie() {
    let server = Server::start().await;
    let mut browser = server.browser();
    let accept = json!({"code": "invite-sam", "password": "a long sentence"});
    let got = browser.post("/auth/accept", accept).await.ok();
    browser.take_cookies(&got);
    let mut line = open(&server, &browser).await.ok().unwrap();
    line.say(json!({"id": 1, "op": "me"})).await;
    assert_eq!(line.next().await["ok"]["user"]["handle"], "sam");
    for origin in ["https://evil.example", "http://localhost:1", "null"] {
        let evil = browser.with("origin", origin);
        assert_eq!(open(&server, &evil).await.err(), Some(403), "{origin}");
    }
    let mut silent = server.stranger();
    silent.cookies = browser.cookies.clone();
    assert_eq!(
        open(&server, &silent).await.err(),
        Some(403),
        "no origin at all"
    );
    assert_eq!(open(&server, &server.browser()).await.err(), Some(401));
    // Without the handshake it is only a page that is not there.
    let plain = browser.get("/v1/live").await;
    assert_eq!(
        (plain.status.as_u16(), plain.error()),
        (426, "unsupported".into())
    );
}

#[tokio::test]
async fn whoever_is_cut_off_hears_nothing_more() {
    let server = Server::start().await;
    let sam = server.program("sam");
    let off = async |line: &mut Line| {
        line.say(json!({"id": 1, "op": "me"})).await;
        let id = line.next().await["ok"]["through"]["id"].clone();
        let off = json!({"id": id, "on": false});
        sam.post("/v1/set_connection", off).await.ok();
    };
    // While it listens.
    let mut one = open(&server, &server.program("sam")).await.ok().unwrap();
    one.watch(json!({"id": 2})).await;
    off(&mut one).await;
    assert_eq!(one.closed().await, 4403);
    // While it only has a line, at the next thing it wants.
    let mut two = open(&server, &server.program("sam")).await.ok().unwrap();
    off(&mut two).await;
    two.say(json!({"id": 3, "op": "get", "ref": "/legal"}))
        .await;
    assert_eq!(two.next().await["error"]["error"], "cut_off");
    assert_eq!(two.closed().await, 4403);
}

#[tokio::test]
async fn nonsense_ends_it() {
    let server = Server::start().await;
    let sam = server.program("sam");
    for nonsense in [
        Message::text("{"),
        Message::text("[1]"),
        Message::text(r#"{"op": "me"}"#),
        Message::text(r#"{"id": {"a": 1}, "op": "me"}"#),
        Message::binary(vec![1, 2, 3]),
    ] {
        let mut line = open(&server, &sam).await.ok().unwrap();
        line.0.send(nonsense.clone()).await.expect("sent");
        assert_eq!(line.closed().await, 1008, "{nonsense:?}");
    }
    let mut line = open(&server, &sam).await.ok().unwrap();
    let huge = format!(r#"{{"id": 1, "op": "{}"}}"#, "x".repeat(17 << 20));
    let _ = line.0.send(Message::text(huge)).await;
    let end = tokio::time::timeout(Duration::from_secs(20), line.0.next()).await;
    let end = end.expect("it does not hang");
    assert!(!matches!(end, Some(Ok(Message::Text(_)))), "{end:?}");
    sam.get("/v1/me").await.ok();
}

/// Somebody who listens and never reads. What waits for them has an end, and
/// they hear that they are behind.
#[tokio::test]
async fn a_slow_listener_is_told_and_costs_nobody_anything() {
    let server = Server::start().await;
    let mut slow = open(&server, &server.program("sam")).await.ok().unwrap();
    slow.watch(json!({"id": 1})).await;
    // A long name, so that the system's own buffers are full soon.
    let name = "n".repeat(250);
    let at = server.core.file("projects", &name, b"x");
    let sam = server.program("sam");
    let path = format!("/v1/write?ref=node:{at}");
    let writes = async {
        for _ in 0..3000 {
            sam.send("POST", &path, "y").await.ok();
        }
    };
    let writes = tokio::time::timeout(Duration::from_secs(60), writes).await;
    writes.expect("nobody waits for the slow one");
    let (mut told, mut behind) = (0, 0);
    while !slow.quiet_or(&mut told, &mut behind).await {}
    assert!(told <= 3000, "{told}");
    slow.say(json!({"id": 2, "op": "me"})).await;
    let mut last = slow.next().await;
    while last["id"] != 2 {
        last = slow.next().await;
    }
    println!("{told} changes one by one, {behind} times behind");
}

impl Line {
    /// Reads one event and counts it. True once nothing more comes.
    async fn quiet_or(&mut self, told: &mut u32, behind: &mut u32) -> bool {
        let next = tokio::time::timeout(Duration::from_millis(500), self.0.next());
        match next.await {
            Err(_) => true,
            Ok(Some(Ok(Message::Text(text)))) => {
                let is_behind = text.contains(r#""type":"behind""#);
                *(if is_behind { behind } else { told }) += 1;
                false
            }
            Ok(Some(Ok(_))) => false,
            Ok(other) => panic!("{other:?}"),
        }
    }
}

/// Everything somebody watches happens at once, while they ask for something
/// that is refused right away. What they are told waits in one queue, and the
/// connection must never wait for room in it itself, or it is stuck for good, and
/// stays when they are cut off.
#[tokio::test]
async fn a_connection_never_waits_for_itself() {
    let server = Server::start().await;
    let mut line = open(&server, &server.program("sam")).await.ok().unwrap();
    for id in 0..64 {
        line.watch(json!({"id": id})).await;
    }
    let (mut to, mut from) = line.0.split();
    let taken = Message::text(json!({"id": 1, "op": "watch"}).to_string());
    let busy = async {
        for _ in 0..40 {
            write(&server, "projects/README.md").await;
            for _ in 0..100 {
                to.feed(taken.clone()).await.expect("sent");
            }
            to.flush().await.expect("sent");
        }
        let last = json!({"id": "last", "op": "me"});
        to.send(Message::text(last.to_string()))
            .await
            .expect("sent");
    };
    let answered = async {
        while let Some(next) = from.next().await {
            if matches!(next, Ok(Message::Text(text)) if text.contains(r#""id":"last""#)) {
                return true;
            }
        }
        false
    };
    let both = async { tokio::join!(busy, answered).1 };
    let answered = tokio::time::timeout(Duration::from_secs(40), both).await;
    assert_eq!(answered, Ok(true), "it is stuck");
}

/// Two letters of JSON can become a hundred times as much in memory.
#[tokio::test]
async fn millions_of_small_values_are_refused_before_they_are_read() {
    let server = Server::start().await;
    let sam = server.program("sam");
    let bomb = |n| format!(r#"{{"id": 1, "op": "me", "x": [{}0]}}"#, "0,".repeat(n));
    // Over HTTP the input may be large, so a bomb is many values in few bytes.
    let got = sam.send("POST", "/v1/me", bomb(1_000_000)).await;
    let said = got.json()["message"].to_string();
    assert!(got.status == 400 && said.contains("values"), "{said}");
    // On the live connection a message is small, so even a bomb under that is
    // refused for its values, before it is read.
    let mut line = open(&server, &sam).await.ok().unwrap();
    line.0
        .send(Message::text(bomb(300_000)))
        .await
        .expect("sent");
    assert_eq!(line.closed().await, 1008);
    // A long text is one value, whatever is in it.
    let text = "a,{[\\\"".repeat(200_000);
    let write = json!({"ref": "/projects/README.md", "text": text});
    sam.post("/v1/write", write).await.ok();
}

/// The device says once where it is, and it counts for every call from then on.
#[tokio::test]
async fn a_time_zone_is_said_once() {
    let server = Server::start().await;
    let sam = server.program("sam");
    for (said, heard) in [
        ("?zone=Pacific/Kiritimati", "Pacific/Kiritimati"),
        ("?zone=Pacific%2FPago_Pago", "Pacific/Pago_Pago"),
        // Without one, or with nonsense, everything works.
        ("", "UTC"),
        ("?zone=", "UTC"),
        (&format!("?zone={}", "x".repeat(500)), "UTC"),
    ] {
        let mut line = open_at(&server, &sam, &format!("/v1/live{said}"))
            .await
            .unwrap_or_else(|no| panic!("{no}"));
        for id in 1..3 {
            line.say(json!({ "id": id, "op": "me" })).await;
            assert_eq!(line.next().await["ok"]["zone"], heard, "{said}");
        }
    }
}
