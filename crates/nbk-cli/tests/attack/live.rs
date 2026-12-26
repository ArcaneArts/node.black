//! The same over a connection that stays open.

use super::*;
use futures_util::{SinkExt, StreamExt};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::{WebSocketStream, client_async};

struct Line(WebSocketStream<TcpStream>);

async fn open(who: &Person) -> Line {
    let at = who.address.trim_start_matches("http://");
    let stream = TcpStream::connect(at).await.unwrap();
    let mut ask = format!("ws://{at}/v1/live").into_client_request().unwrap();
    let key = format!("Bearer {}", who.key).parse().unwrap();
    ask.headers_mut().insert("authorization", key);
    Line(client_async(ask, stream).await.unwrap().0)
}

impl Line {
    async fn say(&mut self, what: Value) {
        self.0.send(Message::text(what.to_string())).await.unwrap();
    }

    /// The next thing it says, or `None` if it is over or quiet for a while.
    async fn next(&mut self) -> Option<Value> {
        loop {
            let next = tokio::time::timeout(Duration::from_secs(3), self.0.next()).await;
            match next.ok()?? {
                Ok(Message::Text(text)) => return Some(serde_json::from_str(&text).unwrap()),
                Ok(Message::Close(_)) | Err(_) => return None,
                Ok(_) => {}
            }
        }
    }

    async fn all(&mut self) -> Vec<Value> {
        let mut out = Vec::new();
        while let Some(said) = self.next().await {
            out.push(said);
        }
        out
    }
}

/// Does something as somebody without holding up the lines.
async fn aside<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    tokio::task::spawn_blocking(work).await.unwrap()
}

/// Everybody has a line of their own and asks a lot at once. Each answer is about
/// whoever asked.
#[tokio::test(flavor = "multi_thread")]
async fn each_line_has_the_answers_of_its_own() {
    let (server, sam) = aside(start).await;
    let mut all = Vec::new();
    for n in 0..6 {
        let sam = sam.clone();
        let who = aside(move || person(&sam, &format!("Person{n}"))).await;
        all.push(tokio::spawn(async move {
            let mut line = open(&who).await;
            for id in 0..100 {
                line.say(json!({ "id": id, "op": "me" })).await;
            }
            let mut ids = Vec::new();
            for _ in 0..100 {
                let said = line.next().await.expect("an answer");
                assert_eq!(said["ok"]["user"]["id"], who.id.as_str());
                ids.push(said["id"].as_i64().unwrap());
            }
            ids.sort_unstable();
            assert_eq!(ids, (0..100).collect::<Vec<_>>());
        }));
    }
    for one in all {
        one.await.unwrap();
    }
    aside(move || drop(server)).await;
}

/// Nobody but somebody who runs everything acts as others on a line either.
#[tokio::test(flavor = "multi_thread")]
async fn a_line_does_not_make_somebody_else_of_you() {
    let (server, sam) = aside(start).await;
    let (eve, ai) = aside({
        let sam = sam.clone();
        move || (person(&sam, "Eve"), sam.connect("mcp", "admin"))
    })
    .await;
    for (who, name) in [(&eve, "Eve"), (&ai, "Sam's AI")] {
        let mut line = open(who).await;
        for (id, op) in ["me", "watch", "list"].into_iter().enumerate() {
            line.say(json!({ "id": id, "op": op, "ref": "/", "act_as": "sam" }))
                .await;
            let said = line.next().await.expect("an answer");
            assert!(said.get("ok").is_none(), "{name}, {op}: {said}");
        }
    }
    aside(move || drop(server)).await;
}

/// Lee listens to a channel. Then Lee is taken out of it, cut off, turned off or
/// removed, or the way they came in goes elsewhere. Nothing of what comes after that
/// arrives, and the line is no way in.
#[tokio::test(flavor = "multi_thread")]
async fn a_line_ends_with_access() {
    let mut wrong = Vec::new();
    for how in [
        "unshare",
        "cut off",
        "turned off",
        "removed",
        "a person moved",
        "an AI moved",
        "an AI was replaced",
        "an AI was taken off",
    ] {
        let (server, sam) = aside(start).await;
        let (dana, lee, at, app, id) = aside({
            let sam = sam.clone();
            move || {
                let (dana, lee, at, _) = channel(&sam);
                let ai = how.starts_with("an AI");
                let kind = if ai { "mcp" } else { "key" };
                let made = lee.ok("connect", json!({ "name": "x", "kind": kind }));
                let mut app = Person {
                    key: made["key"].as_str().unwrap().to_owned(),
                    ..lee.clone()
                };
                // Where Lee is signed in themselves.
                if how == "a person moved" {
                    app = lee.clone();
                }
                let id = made["connection"]["id"].clone();
                lee.ok("add_avatar", json!({ "name": "Other" }));
                (dana, lee, at, app, id)
            }
        })
        .await;
        let mut line = open(&app).await;
        line.say(json!({ "id": 1, "op": "watch", "on": [at] }))
            .await;
        assert_eq!(line.next().await.unwrap()["ok"], json!({}));
        let say = |text: &str| {
            let (dana, at, text) = (dana.clone(), at.clone(), text.to_owned());
            aside(move || {
                let typing = json!({ "ref": at, "message": "typing", "values": {} });
                let typing = dana.run("signal", typing).status;
                let arrive = json!({ "ref": at, "screen": text, "place": text });
                dana.ok("arrive", arrive);
                let send = json!({ "ref": at, "action": "send", "input": { "text": text } });
                dana.ok("call", send);
                typing
            })
        };
        let typing = say("before").await;
        let before = line.all().await;
        assert!(before.len() >= 2, "{typing}: {before:?}");

        let (at_, how_) = (at.clone(), how);
        aside({
            let (sam, lee) = (sam.clone(), lee.clone());
            move || match how_ {
                "unshare" => sam.ok("unshare", json!({ "ref": at_, "user": lee.id })),
                "cut off" => lee.ok("set_connection", json!({ "id": id, "on": false })),
                "removed" => sam.ok("remove_avatar", json!({ "user": lee.id, "to": sam.id })),
                "a person moved" => {
                    lee.ok("take_way_in", json!({ "way": "person", "to": "other" }))
                }
                "an AI moved" => lee.ok("take_way_in", json!({ "way": "mcp", "to": "other" })),
                "an AI was replaced" => lee.ok("connect", json!({ "name": "y", "kind": "mcp" })),
                "an AI was taken off" => lee.ok("take_way_in", json!({ "way": "mcp" })),
                _ => sam.ok("turn_avatar", json!({ "user": lee.id, "on": false })),
            }
        })
        .await;
        // Something about losing access may come, and nothing about the channel.
        let _ = line.all().await;
        say("after").await;
        let told = line.all().await;
        if told.iter().any(|said| said.to_string().contains(&*at)) {
            wrong.push(format!("{how}: heard {told:?}"));
        }
        let ask = json!({ "id": 2, "op": "query", "ref": at, "query": { "kind": "message" } });
        if line.0.send(Message::text(ask.to_string())).await.is_ok()
            && let Some(said) = line.next().await
            && said.get("ok").is_some()
        {
            wrong.push(format!("{how}: still reads {said}"));
        }
        aside(move || drop(server)).await;
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
