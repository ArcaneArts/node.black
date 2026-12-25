//! The lasting connection to the server, for hearing at once what changes, who is there and who is
//! typing. The page speaks on it. This passes everything on, because only Rust has the key.

use super::{Line, http};
use futures_util::{SinkExt, StreamExt};
use reqwest::{StatusCode, Version, header};
use std::{collections::HashMap, sync::Mutex};
use tauri::{State, async_runtime::spawn, ipc::Channel};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio_tungstenite::{
    WebSocketStream,
    tungstenite::{
        Message,
        handshake::{client::generate_key, derive_accept_key},
        protocol::Role,
    },
};

/// What a closed connection says if the server did not say anything.
const BROKE: u16 = 1006;

/// What the page hears.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Frame {
    Open,
    Text(String),
    Closed(u16),
}

/// The open ones, by the number the page gave them. What is dropped here is closed.
#[derive(Default)]
pub(crate) struct Lives(Mutex<HashMap<u32, UnboundedSender<String>>>);

/// Opens one. Everything after that comes through `heard`.
#[tauri::command]
pub(crate) async fn live_open(
    line: State<'_, Line>,
    lives: State<'_, Lives>,
    id: u32,
    heard: Channel<Frame>,
) -> Result<(), http::Fail> {
    let server = line.server().await?;
    let (to, from) = unbounded_channel();
    if let Ok(mut all) = lives.0.lock() {
        all.insert(id, to);
    }
    spawn(async move {
        let say = |frame| heard.send(frame).is_ok();
        let code = run(&server, from, say).await;
        let _ = heard.send(Frame::Closed(code));
    });
    Ok(())
}

/// Says something on it.
#[tauri::command]
pub(crate) fn live_say(lives: State<'_, Lives>, id: u32, text: String) {
    if let Ok(all) = lives.0.lock()
        && let Some(to) = all.get(&id)
    {
        let _ = to.send(text);
    }
}

/// Closes it.
#[tauri::command]
pub(crate) fn live_close(lives: State<'_, Lives>, id: u32) {
    if let Ok(mut all) = lives.0.lock() {
        all.remove(&id);
    }
}

/// Passes on what is said, until one side ends it. Gives the code it ended with.
async fn run(
    server: &http::Server,
    mut from: UnboundedReceiver<String>,
    say: impl Fn(Frame) -> bool,
) -> u16 {
    let Some(mut live) = connect(server).await else {
        return BROKE;
    };
    if !say(Frame::Open) {
        return BROKE;
    }
    loop {
        tokio::select! {
            text = from.recv() => match text {
                Some(text) => if live.send(Message::text(text)).await.is_err() { return BROKE },
                None => {
                    let _ = live.close(None).await;
                    return 1000;
                }
            },
            heard = live.next() => match heard {
                Some(Ok(Message::Text(text))) => if !say(Frame::Text(text.to_string())) { return BROKE },
                Some(Ok(Message::Close(why))) => return why.map_or(1005, |why| why.code.into()),
                // A ping is answered with the next thing that is read or sent.
                Some(Ok(_)) => {}
                Some(Err(_)) | None => return BROKE,
            },
        }
    }
}

/// Asks for it with the same client as everything else, so the same certificates count.
async fn connect(server: &http::Server) -> Option<WebSocketStream<reqwest::Upgraded>> {
    let key = generate_key();
    let address = server.address.join("/v1/live").ok()?;
    let answer = http::client_for_live()
        .get(address)
        .version(Version::HTTP_11)
        .bearer_auth(server.key.as_ref()?)
        .header(header::CONNECTION, "Upgrade")
        .header(header::UPGRADE, "websocket")
        .header(header::SEC_WEBSOCKET_VERSION, "13")
        .header(header::SEC_WEBSOCKET_KEY, &key)
        .send()
        .await
        .ok()?;
    let accept = answer.headers().get(header::SEC_WEBSOCKET_ACCEPT)?;
    if answer.status() != StatusCode::SWITCHING_PROTOCOLS
        || accept.as_bytes() != derive_accept_key(key.as_bytes()).as_bytes()
    {
        return None;
    }
    let raw = answer.upgrade().await.ok()?;
    Some(WebSocketStream::from_raw_socket(raw, Role::Client, None).await)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use tauri::Url;
    use tokio::net::TcpListener;
    use tokio_tungstenite::tungstenite::{
        handshake::server::{Request, Response},
        protocol::{CloseFrame, frame::coding::CloseCode},
    };

    #[tokio::test]
    #[allow(clippy::result_large_err)]
    async fn what_is_said_goes_both_ways_with_the_key() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = Url::parse(&format!("http://{}", listener.local_addr().unwrap())).unwrap();
        tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let knows = |ask: &Request, answer: Response| {
                assert_eq!(ask.uri().path(), "/v1/live");
                assert_eq!(ask.headers()["authorization"], "Bearer nbk_1");
                // A browser sends this, and the server takes us for one if we do.
                assert!(!ask.headers().contains_key("origin"));
                Ok(answer)
            };
            let mut live = tokio_tungstenite::accept_hdr_async(stream, knows)
                .await
                .unwrap();
            let heard = live.next().await.unwrap().unwrap();
            live.send(Message::text(format!("you said {heard}")))
                .await
                .unwrap();
            let why = CloseFrame {
                code: CloseCode::from(4401),
                reason: "".into(),
            };
            live.close(Some(why)).await.unwrap();
        });
        let server = http::Server {
            http: http::client(),
            address,
            key: Some("nbk_1".into()),
        };
        let (to, from) = unbounded_channel();
        to.send("hello".into()).unwrap();
        let heard = Arc::new(Mutex::new(Vec::new()));
        let mine = heard.clone();
        let say = move |frame| {
            mine.lock().unwrap().push(frame);
            true
        };
        assert_eq!(run(&server, from, say).await, 4401);
        let all = heard.lock().unwrap().clone();
        assert_eq!(all, [Frame::Open, Frame::Text("you said hello".into())]);
    }
}
