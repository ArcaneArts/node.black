//! Several people in one text, and what happens when one of them may not be
//! there any more.

use super::*;
use futures_util::{SinkExt, StreamExt};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::{WebSocketStream, client_async};

struct Text {
    line: WebSocketStream<TcpStream>,
    version: u64,
    can_write: bool,
}

impl Text {
    async fn open(who: &Person, at: &str, client: &str) -> Result<Self, u16> {
        let host = who.address.trim_start_matches("http://");
        let stream = TcpStream::connect(host).await.unwrap();
        let ask = format!("ws://{host}/v1/text?ref={at}");
        let mut ask = ask.into_client_request().unwrap();
        let key = format!("Bearer {}", who.key).parse().unwrap();
        ask.headers_mut().insert("authorization", key);
        let line = match client_async(ask, stream).await {
            Ok((line, _)) => line,
            Err(tokio_tungstenite::tungstenite::Error::Http(no)) => {
                return Err(no.status().as_u16());
            }
            Err(e) => panic!("{e}"),
        };
        let mut text = Self {
            line,
            version: 0,
            can_write: false,
        };
        let join = json!({ "client": client }).to_string();
        text.line.send(Message::text(join)).await.unwrap();
        while text.version == 0 && !text.can_write {
            let Some(said) = text.next().await else { break };
            if said["type"] == "welcome" {
                text.version = said["version"].as_u64().unwrap();
                text.can_write = said["can_write"] == true;
                break;
            }
        }
        Ok(text)
    }

    /// The next thing it says, or `None` if it is over or quiet for a while.
    async fn next(&mut self) -> Option<Value> {
        loop {
            let next = tokio::time::timeout(Duration::from_secs(2), self.line.next()).await;
            match next.ok()?? {
                Ok(Message::Text(text)) => {
                    let said: Value = serde_json::from_str(&text).unwrap();
                    if said["type"] == "updates" {
                        let more = said["updates"].as_array().unwrap().len() as u64;
                        self.version = said["version"].as_u64().unwrap() + more;
                    }
                    if said["type"] == "access" {
                        self.can_write = said["can_write"] == true;
                    }
                    return Some(said);
                }
                Ok(Message::Close(_)) | Err(_) => return None,
                Ok(_) => {}
            }
        }
    }

    async fn all(&mut self) {
        while self.next().await.is_some() {}
    }

    /// Until everybody has got one more change.
    async fn updated(&mut self) {
        while let Some(said) = self.next().await {
            if said["type"] == "updates" {
                return;
            }
        }
    }

    /// Writes something at the start of a text that is this long.
    async fn write(&mut self, word: &str, long: usize) -> bool {
        let change = json!([[0, word], long]);
        let push = json!({ "type": "push", "version": self.version, "changes": [change] });
        let sent = self.line.send(Message::text(push.to_string()));
        sent.await.is_ok()
    }
}

async fn aside<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    tokio::task::spawn_blocking(work).await.unwrap()
}

/// What the file says, once everything is saved.
async fn file(who: &Person, at: &str) -> String {
    let (who, at) = (who.clone(), at.to_owned());
    let path = format!("/v1/read?ref={at}");
    aside(move || who.get(&path, &[]).text).await
}

/// A text of Sam's, "one", which Lee can read for good, and write for a while.
async fn text(write: Option<i64>) -> (Server, Person, Person, String) {
    aside(move || {
        let (server, sam) = start();
        let lee = person(&sam, "Lee");
        sam.make("/", "team", "folder", json!({}));
        let new = json!({ "in": "/team", "name": "a.txt", "text": "one" });
        let at = sam.ok("create", new)["entry"]["ref"].clone();
        let at = at.as_str().unwrap().to_owned();
        sam.share("/team", &lee, "read");
        let until = write.map(|long| now() + long);
        let share = json!({ "ref": at, "user": lee.id, "level": "write", "until": until });
        sam.ok("share", share);
        (server, sam, lee, at)
    })
    .await
}

/// Lee may write until some moment, and read after that. The line stays open.
#[tokio::test(flavor = "multi_thread")]
async fn nobody_writes_in_a_text_after_their_time() {
    let (server, sam, lee, at) = text(Some(6000)).await;
    let mut of_lee = Text::open(&lee, &at, "lee").await.unwrap();
    let mut of_sam = Text::open(&sam, &at, "sam").await.unwrap();
    assert!(of_lee.can_write && of_sam.can_write);
    // Longer than the server takes to look at somebody again by itself.
    for _ in 0..40 {
        tokio::time::sleep(Duration::from_secs(1)).await;
        let _ = tokio::time::timeout(Duration::from_millis(1), of_lee.line.next()).await;
    }
    of_lee.write("LATE ", 3).await;
    of_sam.all().await;
    let long = 3 + if of_sam.version > 0 { 5 } else { 0 };
    of_sam.write("fine ", long).await;
    of_sam.all().await;
    let now = file(&sam, &at).await;
    aside(move || drop(server)).await;
    assert!(now.contains("fine"), "{now}");
    assert!(!now.contains("LATE"), "Lee still writes: {now}");
}

/// Lee's line is slow, or Lee keeps it slow. Meanwhile Sam takes Lee out, and is
/// told that it is done. Nothing of Lee's comes after that.
#[tokio::test(flavor = "multi_thread")]
async fn a_slow_line_does_not_outlast_access() {
    let mut late = Vec::new();
    for round in 0..4 {
        let (server, sam, lee, at) = text(None).await;
        let mut of_sam = Text::open(&sam, &at, "sam").await.unwrap();
        let mut of_lee = Text::open(&lee, &at, "lee").await.unwrap();
        // More than fits in a line that nobody reads from.
        let much = "x".repeat(700_000);
        let mut long = 3;
        for _ in 0..9 {
            of_sam.write(&much, long).await;
            of_sam.updated().await;
            long += much.len();
        }
        let (sam_, lee_, at_) = (sam.clone(), lee.clone(), at.clone());
        aside(move || {
            sam_.ok("unshare", json!({ "ref": at_, "user": lee_.id }));
            sam_.ok("unshare", json!({ "ref": "/team", "user": lee_.id }));
        })
        .await;
        tokio::time::sleep(Duration::from_secs(1)).await;
        // For the version that Lee knows. The server moves it over the rest.
        for _ in 0..20 {
            if !of_lee.write("LATE ", 3).await {
                break;
            }
        }
        of_lee.all().await;
        of_sam.all().await;
        let extra = (of_sam.version - 9) as usize * 5;
        of_sam.write("fine ", long + extra).await;
        of_sam.all().await;
        let now = file(&sam, &at).await;
        aside(move || drop(server)).await;
        if now.contains("LATE") {
            late.push((round, now.matches("LATE").count()));
        }
    }
    assert!(late.is_empty(), "round and how many of Lee's: {late:?}");
}

/// Eve cannot open the text. That Eve asks for it changes nothing about it, such
/// as when it is saved.
#[tokio::test(flavor = "multi_thread")]
async fn whoever_cannot_open_a_text_does_not_save_it() {
    let (server, sam, _lee, at) = text(None).await;
    let eve = aside({
        let sam = sam.clone();
        move || person(&sam, "Eve")
    })
    .await;
    assert_eq!(Text::open(&eve, &at, "eve").await.err(), Some(403));
    let mut of_sam = Text::open(&sam, &at, "sam").await.unwrap();
    let mut saved = 0;
    for letter in 0..10 {
        of_sam.write("a", 3 + letter).await;
        of_sam.updated().await;
        let (eve, at) = (eve.clone(), at.clone());
        aside(move || eve.run("read", json!({ "ref": at }))).await;
        // Well before it is saved by itself.
        let said = tokio::time::timeout(Duration::from_millis(500), of_sam.next()).await;
        if let Ok(Some(said)) = said
            && said["type"] == "saved"
        {
            saved += 1;
        }
    }
    aside(move || drop(server)).await;
    assert!(saved <= 1, "Eve had it saved {saved} times");
}
