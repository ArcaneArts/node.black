//! The connection that stays open, for hearing at once what changes.

use crate::{Remote, broken, gone, read};
use futures_util::{SinkExt, StreamExt};
use nbk_core::op::{Op, Watch};
use nbk_core::{Error, Event, Result};
use nbk_driver::Value;
use reqwest::{Client, Upgraded, Version, header};
use std::sync::OnceLock;
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::Duration;
use tokio::task::AbortHandle;
use tokio::time::timeout;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::handshake::client::generate_key;
use tokio_tungstenite::tungstenite::handshake::derive_accept_key;
use tokio_tungstenite::tungstenite::protocol::Role;

/// How long nothing may happen before whoever listens gets to do something else.
const QUIET: Duration = Duration::from_secs(1);
/// How long the server may say nothing at all. It makes sure every 30 seconds
/// that we are there, so after this the connection is gone, and nobody told us.
/// That is what sleeping does to a computer.
pub(crate) const SILENT: Duration = Duration::from_secs(75);
/// How long it may take until the server listens to us.
pub(crate) const OPENING: Duration = Duration::from_secs(20);
/// The most that one message may be, as on the server.
const LARGEST: usize = 16 << 20;

pub(crate) type Line = WebSocketStream<Upgraded>;

/// A client that never speaks HTTP/2, which has no such connections. Apart from
/// that it is like [`client`](crate::client).
fn client() -> &'static Client {
    static ONE: OnceLock<Client> = OnceLock::new();
    // Silence is measured here, because it is nothing special on this one.
    ONE.get_or_init(|| crate::built(Client::builder().http1_only()))
}

/// What happens, one after the other, and nothing now and then in between.
struct Heard {
    from: Receiver<Event>,
    task: AbortHandle,
}

impl Iterator for Heard {
    type Item = Option<Event>;

    fn next(&mut self) -> Option<Self::Item> {
        match self.from.recv_timeout(QUIET) {
            Ok(event) => Some(Some(event)),
            Err(RecvTimeoutError::Timeout) => Some(None),
            Err(RecvTimeoutError::Disconnected) => None,
        }
    }
}

impl Drop for Heard {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Remote {
    /// Starts to listen. Gives what happens once the server says that it tells us.
    pub(crate) fn listen(
        &self,
        watch: Watch,
    ) -> Result<Box<dyn Iterator<Item = Option<Event>> + Send>> {
        let mut ask = Op::from(watch).input().map_err(broken)?;
        ask["id"] = 1.into();
        ask["op"] = "watch".into();
        let address = self.address.join("/v1/live").map_err(broken)?;
        let key = self.key.clone();
        let mut line = self.wait(async move {
            let open = async {
                let mut line = connect(address, &key).await?;
                let ask = Message::text(ask.to_string());
                line.send(ask).await.map_err(|_| gone())?;
                // Nothing comes before that.
                let first = said(&mut line).await.ok_or_else(gone)?;
                match first.get("error") {
                    Some(error) => Err(serde_json::from_value(error.clone()).unwrap_or(gone())),
                    None => Ok(line),
                }
            };
            timeout(OPENING, open).await.unwrap_or_else(|_| Err(gone()))
        })?;
        let (to, from) = channel();
        let task = self.runtime.spawn(async move {
            while let Some(mut said) = said(&mut line).await {
                // Without one, it says that it tells us nothing more.
                let Some(event) = said.get_mut("event").map(Value::take) else {
                    return;
                };
                // A newer server may tell of things that we do not know.
                let Ok(event) = serde_json::from_value(event) else {
                    continue;
                };
                if to.send(event).is_err() {
                    return;
                }
            }
        });
        let task = task.abort_handle();
        Ok(Box::new(Heard { from, task }))
    }
}

/// What the server says next, or nothing if it is over.
async fn said(line: &mut Line) -> Option<Value> {
    loop {
        match timeout(SILENT, line.next()).await.ok()?? {
            Ok(Message::Text(text)) => return serde_json::from_str(&text).ok(),
            // A ping is answered with the next thing that is read.
            Ok(Message::Ping(_) | Message::Pong(_)) => {}
            Ok(_) | Err(_) => return None,
        }
    }
}

/// Turns a request into a connection that stays open.
pub(crate) async fn connect(address: url::Url, key: &str) -> Result<Line> {
    let ours = generate_key();
    let ask = client()
        .get(address)
        .version(Version::HTTP_11)
        .bearer_auth(key)
        .header(header::CONNECTION, "Upgrade")
        .header(header::UPGRADE, "websocket")
        .header(header::SEC_WEBSOCKET_VERSION, "13")
        .header(header::SEC_WEBSOCKET_KEY, &ours);
    let answer = ask.send().await.map_err(|_| gone())?;
    let status = answer.status().as_u16();
    if status != 101 {
        return Err(match read(answer).await {
            Err(error @ (Error::SignedOut | Error::CutOff)) => error,
            _ if [429, 502, 503, 504].contains(&status) => gone(),
            // Something in between does not let it through, or the server does not know it.
            _ => Error::unsupported("listening here"),
        });
    }
    let accepts = answer.headers().get(header::SEC_WEBSOCKET_ACCEPT);
    if accepts.map(|it| it.as_bytes()) != Some(derive_accept_key(ours.as_bytes()).as_bytes()) {
        return Err(Error::unsupported("listening here"));
    }
    let raw = answer.upgrade().await.map_err(|_| gone())?;
    let limits = tokio_tungstenite::tungstenite::protocol::WebSocketConfig::default()
        .max_message_size(Some(LARGEST))
        .max_frame_size(Some(LARGEST));
    Ok(WebSocketStream::from_raw_socket(raw, Role::Client, Some(limits)).await)
}
